use std::fs;

#[test]
fn seeded_macos_account_selects_one_archive_and_its_own_startup() {
    use super::{compile_presented_app, emit_links, host_sources, root, MacosAppConfig};
    let work = tempfile::tempdir().unwrap();
    let mut account = None;
    for name in ["notes/release", "hello", "notes", "notes/fixtures/local"] {
        let dir = root().join("apps").join(name);
        let app = compile_presented_app(&dir, None, false).unwrap();
        let expected = name == "notes/release";
        for release in [false, true] {
            let mut config = MacosAppConfig::load(&dir).unwrap();
            let mut selected = app.select(&mut config, release);
            let local = name == "notes/fixtures/local";
            assert_eq!(selected.origin, local || expected, "{name}");
            assert_eq!(selected.archive_plan.piece == "origin", local, "{name}");
            if selected.origin {
                assert!(!selected.no_std && !selected.tier2 && !selected.custom_fonts);
                assert!(!selected.archive_plan.ibex_carrier && !selected.archive_plan.tier2);
            }
            if expected {
                assert_eq!(config.url_schemes, ["com.exact.notebookauth"]);
                assert!(!selected.transport && !selected.worker_engine && !selected.multi_window);
                account = selected.account.clone();
            }
            let matches = |s: &super::SelectedPlan| {
                let (header, swift) = emit_links(s);
                let paths = host_sources(s, work.path(), false);
                let has = |file: &str| paths.iter().any(|p| p.ends_with(file));
                [
                    s.archive_plan.piece == "account-origin",
                    has("AccountStartup.swift"),
                    has("AccountOriginHost.swift"),
                    has("AuthHost.swift"),
                    header.contains("exact_account_origin_begin"),
                    swift.contains("MacAccountStartup.begin"),
                    swift.contains(super::ACCOUNT_SIGNING_REMEDY),
                    swift.contains("let queryAppScrollQuiet = exact_account_view_scroll_quiet"),
                    swift.contains("closeAuthHost(host)"),
                    swift.contains("com.exact.notebookauth:/oauth"),
                ]
                .into_iter()
                .all(|found| found == expected)
                    && (!expected
                        || (!has("OriginStartup.swift")
                            && !swift.contains("exact_origin_view_")
                            && !swift.contains("MacTransportHost")))
            };
            assert!(matches(&selected), "{name}, release={release}");
            if selected.origin {
                selected.router = true;
                selected.haptic_commands = true;
                let (_, swift) = emit_links(&selected);
                assert_eq!(swift.contains("let exact_session_back = "), local);
                let owner = if expected { "account" } else { "origin" };
                let drain = format!("let takeHapticCommands = exact_{owner}_view_take_haptics\n");
                assert!(swift.contains(&drain), "{name}");
            }
            // Drop the hooks from the account build or leak them into another product.
            selected.account = if expected { None } else { account.clone() };
            assert!(!matches(&selected), "{name}");
        }
    }
}

/// Add a link or a button that runs the given action to the release editor.
#[cfg(test)]
fn editor_with(app: &std::path::Path, line: &str) -> std::path::PathBuf {
    if line.starts_with("link ") {
        return editor_control(
            app,
            "",
            &format!("        {line}:\n          text \"Other\"\n"),
        );
    }
    editor_control(
        app,
        &format!("  action other:\n    {line}\n"),
        "        button \"Other\" press=other\n",
    )
}

fn editor_control(app: &std::path::Path, action: &str, control: &str) -> std::path::PathBuf {
    let notes = super::root().join("apps/notes/release");
    fs::copy(notes.join("app.json"), app.join("app.json")).unwrap();
    let mut source = fs::read_to_string(notes.join("app.contract")).unwrap();
    for (at, more) in [
        ("  action signOut:\n", action),
        ("        button \"Sign out\"", control),
    ] {
        assert_eq!(source.matches(at).count(), 1);
        source = source.replace(at, &format!("{more}{at}"));
    }
    let path = app.join("app.contract");
    fs::write(&path, source).unwrap();
    path
}

#[test]
fn collection_windows_link_only_the_requested_screen_reader() {
    use super::{compile_presented_app, MacosAppConfig};
    for (name, owner) in [("fixtures/local", "origin"), ("release", "account")] {
        let app = tempfile::tempdir().unwrap();
        let notes = super::root().join("apps/notes").join(name);
        fs::copy(notes.join("app.json"), app.path().join("app.json")).unwrap();
        let source = fs::read_to_string(notes.join("app.contract")).unwrap();
        for (field, ty) in [
            ("width", "number"),
            ("orientationAngle", "number"),
            ("liquidGlassAvailable", "bool"),
        ] {
            let body = source.replacen("  view:\n    column gap=8:", &format!(
                "  resource screen = exactViewport() as shape Screen\n  view:\n    column gap=8:\n      text `${{screen.{field}}}`"
            ), 1);
            fs::write(
                app.path().join("app.contract"),
                format!("type Screen = {{ {field}: {ty} }}\n{body}"),
            )
            .unwrap();
            let presented = compile_presented_app(app.path(), None, false).unwrap();
            let mut config = MacosAppConfig::load(app.path()).unwrap();
            let selected = presented.select(&mut config, true);
            let (header, swift) = super::emit_links(&selected);
            let entry = format!("exact_{owner}_view_resize_with_window_insets_and_preferences");
            assert_eq!(header.contains(&entry), field != "width", "{name} {field}");
            assert_eq!(
                swift.contains("exact_account_display"),
                owner == "account" && field != "width"
            );
            assert_eq!(
                swift.contains("CGDisplayRotation"),
                field == "orientationAngle"
            );
            assert_eq!(swift.contains("1 << 28"), field == "liquidGlassAvailable");
        }
    }
}

#[test]
fn a_local_collection_samples_the_size_of_a_split_sidebar() {
    use super::{compile_presented_app, MacosAppConfig};
    let app = tempfile::tempdir().unwrap();
    let local = super::root().join("apps/notes/fixtures/local");
    fs::copy(local.join("app.json"), app.path().join("app.json")).unwrap();
    let source = fs::read_to_string(local.join("app.contract")).unwrap();
    let (_, notes) = source.split_once("type Note =").unwrap();
    let view = "    column gap=8:";
    assert!(notes.contains(view));
    let notes = notes.replacen(view, &format!("{view}\n      outlet"), 1);
    for (style, sidebar) in [("sidebar", true), ("inset-grouped", false)] {
        let body = format!(
            r#"routes nav:
  notes "/" split Library width=320 minWidth=600:
    note "/notes/:id" Detail

type Note ={notes}
component Library:
  view:
    column navigationScroll="library":
      list id="library" listStyle="{style}":
        section:
          text "Library"

component Detail:
  view:
    text "Detail"
"#
        );
        fs::write(app.path().join("app.contract"), body).unwrap();
        let presented = compile_presented_app(app.path(), None, false).unwrap();
        let mut config = MacosAppConfig::load(app.path()).unwrap();
        let selected = presented.select(&mut config, true);
        assert!(selected.origin);
        assert_eq!(selected.archive_plan.mac_sidebar_list, sidebar);
        let (header, swift) = super::emit_links(&selected);
        let entry = "exact_origin_view_resize_with_window_insets_and_preferences";
        assert_eq!(header.contains(entry), sidebar);
        assert_eq!(swift.contains("func sampleSidebarSize(_ view"), sidebar);
    }
}

#[test]
fn collection_windows_measure_only_the_margins_and_corners_they_use() {
    use super::{compile_presented_app, MacosAppConfig};
    for (name, owner) in [("release", "account"), ("fixtures/local", "origin")] {
        let app = tempfile::tempdir().unwrap();
        let notes = super::root().join("apps/notes").join(name);
        fs::copy(notes.join("app.json"), app.path().join("app.json")).unwrap();
        let source = fs::read_to_string(notes.join("app.contract")).unwrap();
        let view = "    column gap=8:";
        assert!(source.contains(view));
        let inset = r#"padding-inline-start="var(--exact-container-margins-inset-start, 16px)""#;
        let radius = r#"border-radius="max(4px, -exact-concentric)""#;
        for (padding, corner, cover, split) in [
            ("", "", false, false),
            ("", "", true, false),
            (inset, "", false, false),
            ("", radius, false, false),
            ("", "", false, true),
            (inset, radius, true, true),
        ] {
            let margins = !padding.is_empty();
            let corners = !corner.is_empty();
            let mut body = source.replacen(
                view,
                &format!("{view}\n      view height=80 {padding} {corner}"),
                1,
            );
            if split {
                let (_, notes) = body.split_once("type Note =").unwrap();
                body = format!(
                    r#"routes nav:
  notes "/" split width=320 minPane=240 maxPane=400 minWidth=600:
    note "/notes/:id"

type Note ={notes}"#
                );
            }
            if cover {
                body = body.replacen(view, r#"    column viewport-fit="cover":"#, 1);
            }
            fs::write(app.path().join("app.contract"), body).unwrap();
            let presented = compile_presented_app(app.path(), None, false).unwrap();
            let mut config = MacosAppConfig::load(app.path()).unwrap();
            let selected = presented.select(&mut config, true);
            let (header, swift) = super::emit_links(&selected);
            let entry = |suffix| header.contains(&format!("exact_{owner}_view_{suffix}("));
            let viewport = margins || corners || cover;
            assert_eq!(selected.viewport, viewport, "{name}");
            assert_eq!(entry("viewport_cover"), viewport);
            assert_eq!(
                selected.nav_chrome, split,
                "{name} cover={cover} split={split}"
            );
            assert_eq!(selected.archive_plan.pane_choice, split);
            assert_eq!(selected.archive_plan.mac_margins, margins);
            assert_eq!(swift.contains("layoutMarginsGuide"), margins);
            assert_eq!(entry("resize_with_window_insets"), margins);
            assert_eq!(entry("resize_with_insets"), viewport && !margins);
            assert_eq!(swift.contains("class WindowCorners"), corners);
            assert_eq!(entry("window_corners"), corners);
            assert_eq!(entry("set_split_width"), split);
        }
    }
}

#[test]
fn macos_account_clock_links_follow_the_open_views_reads() {
    use super::{compile_presented_app, MacosAppConfig};
    let app = tempfile::tempdir().unwrap();
    let path = editor_control(app.path(), "", "");
    let plain = fs::read_to_string(&path)
        .unwrap()
        .replace("  resource wall = exactTime() as shape Clock\n", "")
        .replace("wall.epochAtZero + ", "");
    for (field, ty, regional) in [
        ("", "", false),
        ("epochAtZero", "number", false),
        ("timeZone", "string", false),
        ("utcOffset", "number", false),
        ("resolvedLocale", "string", false),
        ("locale", "string", false),
        ("firstDayOfWeek", "number", true),
        ("formatLocale", "string", true),
        ("tables", "", true),
    ] {
        if field == "tables" {
            fs::create_dir(app.path().join("strings")).unwrap();
            for lang in ["en", "de"] {
                fs::write(app.path().join(format!("strings/{lang}.json")), "{}").unwrap();
            }
        }
        let mut source = plain.clone();
        if !ty.is_empty() {
            source = source
                .replace("epochAtZero: number", &format!("{field}: {ty}"))
                .replace(
                    "  view:",
                    "  resource wall = exactTime() as shape Clock\n  view:",
                )
                .replacen(
                    "    column gap=8:",
                    &format!("    column gap=8:\n      text `${{wall.{field}}}`"),
                    1,
                );
        }
        fs::write(&path, source).unwrap();
        let compiled = contract::compile_path_collection_mapped(&path).unwrap();
        crate::admit::admit_collection(&compiled).unwrap();
        let presented = compile_presented_app(app.path(), None, false).unwrap();
        for release in [false, true] {
            let mut config = MacosAppConfig::load(app.path()).unwrap();
            let selected = presented.select(&mut config, release);
            assert!(selected.account.is_some());
            let (header, swift) = super::emit_links(&selected);
            let clock = !field.is_empty();
            assert!(selected.clock);
            assert!(swift.contains("exact_session_live_clock(session, macHostNowMs)"));
            assert_eq!(selected.archive_plan.localized, regional, "{field}");
            assert_eq!(swift.contains("func exactMacLocale("), regional);
            assert_eq!(
                header.contains("exact_account_view_refresh_wall_clock"),
                clock,
                "{field}"
            );
            assert_eq!(swift.contains("observeWallClock(host)"), clock);
            assert_eq!(
                swift.contains("NSLocale.currentLocaleDidChangeNotification"),
                regional || matches!(field, "locale" | "resolvedLocale"),
                "{field}"
            );
            assert!(!header.contains("exact_origin_view_refresh_wall_clock"));
        }
    }
}

fn restoring_editor(app: &std::path::Path, line: &str) -> std::path::PathBuf {
    let path = editor_with(app, line);
    let source = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        source.replace(r#"state opened = """#, r#"state opened = "" restore"#),
    )
    .unwrap();
    path
}

/// The windows of an account app share its origin, and an app with one window links nothing for it.
#[test]
fn a_macos_account_app_that_can_open_another_window_shares_its_origin() {
    use super::{compile_presented_app, emit_links, host_sources, MacosAppConfig};
    let work = tempfile::tempdir().unwrap();
    for (line, several) in [
        ("nav = push(nav, path(\"note\", \"other\"))", false),
        ("openWindow(path(\"note\", \"other\"), reuse=false)", true),
        (r#"link href="/notes/42" target="_blank""#, true),
    ] {
        let app = tempfile::tempdir().unwrap();
        let path = restoring_editor(app.path(), line);
        let compiled = contract::compile_path_collection_mapped(&path).unwrap();
        crate::admit::admit_collection(&compiled).unwrap();
        let presented = compile_presented_app(app.path(), None, false).unwrap();
        for release in [false, true] {
            let mut config = MacosAppConfig::load(app.path()).unwrap();
            let selected = presented.select(&mut config, release);
            let (header, swift) = emit_links(&selected);
            let sources = host_sources(&selected, work.path(), false);
            if line.starts_with("link ") {
                assert!(!selected.hrefs, "account links must reach Core as presses");
            }
            assert!(header.contains("exact_account_view_waiting_for_login"));
            assert_eq!(swift.contains("restoring: window)"), several);
            let begins = |name: &str| swift.contains(&format!("{name}.begin(in: host)"));
            let found = [
                selected.archive_plan.account_windows,
                ["AccountWindows.swift", "MacAccountWindows.swift"]
                    .iter()
                    .all(|name| sources.iter().any(|p| p.ends_with(name))),
                header.contains("exact_account_origin_open_window"),
                begins("MacAccountWindows"),
                swift.contains("MacAccountWindows.open(askedBy: host)"),
                !begins("MacAccountStartup"),
                !swift.contains("exact_account_origin_mount("),
                !swift.contains("func drainAppWindowIntents(_ host: SessionView) {}"),
            ];
            assert_eq!(found, [several; 8], "{line}, release={release}");
        }
    }
}

/// Such an app draws the aside in its page, and its session has no owner for a pane.
#[test]
fn collection_windows_keep_a_custom_sidebar_in_the_page() {
    use super::{compile_presented_app, emit_links, MacosAppConfig};
    for (name, owner) in [("fixtures/local", "origin"), ("release", "account")] {
        let notes = super::root().join("apps/notes").join(name);
        let source = fs::read_to_string(notes.join("app.contract")).unwrap();
        let links = |look: &str| {
            let app = tempfile::tempdir().unwrap();
            fs::copy(notes.join("app.json"), app.path().join("app.json")).unwrap();
            let column = "  view:\n    column gap=8:\n";
            assert_eq!(source.matches(column).count(), 1);
            let aside = format!(
                "{column}      aside toolbarPlacement=\"sidebar\"{look}:\n        button \"Side\" press=pick\n"
            );
            let source = source.replace(column, &aside);
            let (types, body) = source.split_once("component ").unwrap();
            let (head, body) = body.split_once('\n').unwrap();
            let source = format!(
                r#"{types}type Size = {{ width: number }}
component {head}
  state presses = 0
  resource size = exactViewport() as shape Size
  action pick:
    presses = presses + 1
{body}"#
            );
            fs::write(app.path().join("app.contract"), source).unwrap();
            let presented = compile_presented_app(app.path(), None, false).unwrap();
            assert!(exact_core_link::plan_uses_custom_sidebar(&presented.plan) == look.is_empty());
            let mut config = MacosAppConfig::load(app.path()).unwrap();
            let selected = presented.select(&mut config, true);
            assert!(selected.origin && !selected.archive_plan.mac_custom_sidebar);
            assert_eq!(selected.account.is_some(), owner == "account");
            emit_links(&selected)
        };
        // Equal sources also name the same symbols.
        assert!(links("") == links(" appearance=\"none\""), "{owner}");
    }
}

/// An app with a collection reports the insets of its scroll views to its own view.
#[test]
fn a_macos_collection_app_binds_the_scroll_entries_of_its_own_view() {
    use super::{compile_presented_app, emit_links, MacosAppConfig};
    let asks = "draftText = (match scrollMetrics(\"list\") { case some(m) => `${m.scrollTop}`, case none => \"\" })";
    for (line, reveal) in [
        (asks, false),
        (r#"scrollIntoView("list")"#, true),
        ("scrollBy(0, 120)", true),
        ("draftText = \"\"", false),
    ] {
        let app = tempfile::tempdir().unwrap();
        let path = editor_with(app.path(), line);
        let compiled = contract::compile_path_collection_mapped(&path).unwrap();
        crate::admit::admit_collection(&compiled).unwrap();
        let presented = compile_presented_app(app.path(), None, false).unwrap();
        let mut config = MacosAppConfig::load(app.path()).unwrap();
        let mut selected = presented.select(&mut config, true);
        for owner in ["account", "origin"] {
            if owner == "origin" {
                selected.account = None;
            }
            let (header, swift) = emit_links(&selected);
            for entry in ["take_host_commands", "acknowledge_host_commands"] {
                let symbol = format!("exact_{owner}_view_{entry}(");
                assert_eq!(header.contains(&symbol), reveal);
                assert_eq!(swift.contains(&symbol), reveal);
            }
            assert_eq!(swift.contains("func macControlMetrics("), owner == "origin");
            for entry in ["next_scroll_sample", "update_scroll_geometry"] {
                let own = format!("exact_{owner}_view_{entry}");
                let bound = format!("let exact_session_{entry} = {own}\n");
                let found = [
                    swift.contains(&bound),
                    header.contains(&format!("int32_t {own}(")),
                    swift.contains("final class MacScrollGeometry"),
                ];
                assert_eq!(found, [selected.scroll; 3], "{owner} {entry} {line}");
            }
        }
    }
}

#[test]
fn a_macos_account_collection_refuses_focus_even_when_it_scrolls() {
    let app = tempfile::tempdir().unwrap();
    let path = editor_with(app.path(), "scrollBy(0, 120)\n    focus(\"editor\")");
    let compiled = contract::compile_path_collection_mapped(&path).unwrap();
    let error = crate::admit::admit_collection(&compiled).unwrap_err();
    assert!(
        error.contains("host commands other than scrolling"),
        "{error}"
    );
}

#[test]
fn account_widgets_are_refused_before_staging_and_in_the_signing_plan() {
    use super::{compile_presented_app, record_signing_plan, MacosBuildOptions};
    use serde_json::json;

    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    let path = editor_control(
        dir,
        "  derive entries = [ReadingEntry(date=1, props=Props(title=draft))]\n",
        "",
    );
    let mut source = fs::read_to_string(&path).unwrap();
    source.push_str(
        r#"
type Props = { title: string }
type ReadingEntry = { date: number, props: Props }
component Reading:
  props:
    title: string
  view:
    text title
"#,
    );
    fs::write(path, source).unwrap();
    let file = dir.join("app.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    manifest["widgets"] = json!([{"kind":"reading","families":["systemSmall"],
        "component":"Reading","props":"Props","refresh":"entries","preview":{"title":""}}]);
    fs::write(file, manifest.to_string()).unwrap();
    let options = MacosBuildOptions {
        unsigned: true,
        release: true,
        ..Default::default()
    };
    let error = record_signing_plan(&mut json!({}), dir, &options, false, &mut Vec::new())
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("cannot publish account collection data"),
        "{error}"
    );
    let build = compile_presented_app(dir, None, true).err().unwrap();
    assert_eq!(build.to_string(), error);
}

#[test]
fn a_macos_account_collection_refuses_shader_canvases() {
    use exact_module_schema::local::shader::PACKAGE_ID;

    let app = tempfile::tempdir().unwrap();
    let path = editor_control(
        app.path(),
        "",
        "        canvas surface=shader(src=\"assets/fog.wgsl\") width=80 height=40 aria-hidden=true\n",
    );
    let file = app.path().join("app.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    manifest["packages"] = serde_json::json!([PACKAGE_ID]);
    fs::write(file, manifest.to_string()).unwrap();
    let source = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("use shader from \"{PACKAGE_ID}\"\n{source}")).unwrap();
    let compiled = contract::compile_path_collection_mapped(&path).unwrap();
    let why = crate::admit::admit_collection(&compiled).unwrap_err();
    assert!(why.contains("shader canvases"), "{why}");
}

/// Document windows and a window that stays when it closes need what the account's windows lack,
/// and so does a window's name.
#[test]
fn a_macos_account_app_is_refused_the_windows_that_it_cannot_have() {
    for placement in [r#"window="tab""#, r#"window="separate""#] {
        let app = tempfile::tempdir().unwrap();
        let path = editor_with(app.path(), &format!(r#"link href="/notes/42" {placement}"#));
        let compiled = contract::compile_path_collection_mapped(&path).unwrap();
        let error = crate::admit::admit_collection(&compiled).unwrap_err();
        assert!(
            error.contains(placement) && error.contains(r#"target="_blank""#),
            "{error}"
        );
    }
    for link in [
        r#"link href="https://example.org/" target="_blank""#,
        r#"link href="/notes/42""#,
    ] {
        let app = tempfile::tempdir().unwrap();
        let path = editor_with(app.path(), link);
        let compiled = contract::compile_path_collection_mapped(&path).unwrap();
        let error = crate::admit::admit_collection(&compiled).unwrap_err();
        assert!(error.contains("internal link"), "{error}");
    }
    let opens = "openWindow(path(\"note\", \"other\"))";
    let stays = "nav = push(nav, path(\"note\", \"other\"))";
    let kept = |on: bool| {
        (
            "\"window\": {",
            format!("\"window\": {{ \"keepRunning\": {on},"),
        )
    };
    let documents = r#""launch_handler": { "client_mode": "navigate-new" }, "auth": {"#;
    let same = || ("\"auth\": {", "\"auth\": {".to_owned());
    let named = [
        (
            "type Clock = {",
            "type Page = {\n  name: string,\n}\n\ntype Clock = {",
        ),
        (
            "  mutation signInAttempt",
            "  resource page = exactPage() as shape Page\n  mutation signInAttempt",
        ),
        (
            "        button \"Sign out\"",
            "        text page.name\n        button \"Sign out\"",
        ),
    ];
    for (line, manifest, name, why) in [
        (opens, kept(false), false, ""),
        (opens, kept(true), false, "supports plain windows"),
        (
            opens,
            ("\"auth\": {", documents.into()),
            false,
            "supports plain windows",
        ),
        (opens, same(), true, "Remove `exactPage().name`"),
        (stays, same(), true, ""),
    ] {
        let app = tempfile::tempdir().unwrap();
        let path = editor_with(app.path(), line);
        let file = app.path().join("app.json");
        let text = fs::read_to_string(&file).unwrap();
        assert_eq!(text.matches(manifest.0).count(), 1, "{}", manifest.0);
        fs::write(&file, text.replace(manifest.0, &manifest.1)).unwrap();
        if name {
            let mut source = fs::read_to_string(&path).unwrap();
            for (at, more) in named {
                assert_eq!(source.matches(at).count(), 1, "{at}");
                source = source.replace(at, more);
            }
            fs::write(&path, source).unwrap();
        }
        let compiled = contract::compile_path_collection_mapped(&path).unwrap();
        let refused = crate::admit::admit_collection(&compiled)
            .err()
            .unwrap_or_default();
        assert_eq!(
            refused.is_empty(),
            why.is_empty(),
            "{line} {manifest:?}: {refused}"
        );
        assert!(refused.contains(why), "{refused}");
    }
}

#[test]
fn seeded_macos_capture_entitlements_remain_independent_of_apple_sign_in() {
    let mut packages = super::local::Packages::default();
    for camera in [false, true] {
        for microphone in [false, true] {
            packages.entitlements.clear();
            let mut keys = String::new();
            for (granted, name) in [
                (microphone, "com.apple.security.device.audio-input"),
                (camera, "com.apple.security.device.camera"),
            ] {
                if granted {
                    packages.entitlements.insert(name);
                    keys += &format!("<key>{name}</key><true/>\n");
                }
            }
            packages.apple_sign_in = false;
            assert_eq!(
                crate::plist::module_entitlements(&packages, "test.probe", true, &[]),
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict>{keys}</dict></plist>"#
                )
            );
            packages.apple_sign_in = true;
            let xml = crate::plist::module_entitlements(&packages, "test.probe", true, &[]);
            assert!(xml.contains(&keys));
            assert_eq!(xml.matches("com.apple.developer.applesignin").count(), 1);
        }
    }
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_macos_grants_require_external_signing_before_staging() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let module = root.join("modules/probe");
    fs::create_dir_all(module.join("macos")).unwrap();
    fs::write(module.join("macos/Probe.swift"), "").unwrap();
    fs::write(
        module.join("module.contract"),
        "module:\n  requires signin.apple\n  async read() -> string\n",
    )
    .unwrap();
    let manifest = root.join("app.json");
    let approved = r#"{"app":{"id":"test.probe","name":"Probe"},"packages":["local/probe"],"grants":["signin.apple"]}"#;
    fs::write(&manifest, approved).unwrap();
    let entry = root.join("app.contract");
    fs::write(&entry, "component App:\n  view:\n    text \"Hello\"\n").unwrap();

    // A file in place of the output directory stops admitted builds before Xcode.
    let build = |release, unsigned, signing_identity| {
        super::build_app(
            root,
            &super::MacosBuildOptions {
                release,
                unsigned,
                signing_identity,
                out_dir: Some(entry.clone()),
                ..Default::default()
            },
        )
        .unwrap_err()
    };
    let staging = build(false, false, None);
    assert!(staging.contains("app.contract/work"), "{staging}");
    let mut unused: serde_json::Value = serde_json::from_str(approved).unwrap();
    unused["host"]["macos"]["resources"] = serde_json::json!([
        {"from":"missing.txt", "to":"Resources/hello.txt"}
    ]);
    fs::write(&manifest, unused.to_string()).unwrap();
    let plan = |release, bundle_id_override| {
        let mut result = serde_json::json!({});
        let mut blockers = Vec::new();
        let options = super::MacosBuildOptions {
            unsigned: true,
            bundle_id_override,
            release,
            ..Default::default()
        };
        super::record_signing_plan(&mut result, root, &options, false, &mut blockers).unwrap();
        assert!(blockers.is_empty());
        result
    };
    assert!(plan(false, None).get("entitlements").is_none());
    fs::write(
        &entry,
        r#"use read from "local/probe"
component App:
  mutation answer as shape string
  action start:
    send answer = read()
  view:
    button "Read" press=start
"#,
    )
    .unwrap();
    fs::write(&manifest, approved.replace("\"signin.apple\"", "")).unwrap();
    let missing = build(false, false, None);
    assert!(
        missing.contains("[manifest-grant-missing]") && missing.contains("signin.apple"),
        "{missing}"
    );

    let mut mixed: serde_json::Value = serde_json::from_str(approved).unwrap();
    mixed["host"]["macos"]["appGroups"] = serde_json::json!(["ABC1234567.shared"]);
    fs::write(&manifest, mixed.to_string()).unwrap();
    let mut blockers = Vec::new();
    let mut result = serde_json::json!({});
    super::record_signing_plan(&mut result, root, &Default::default(), false, &mut blockers)
        .unwrap();
    assert_eq!(blockers, [build(false, false, None)]);
    fs::write(&manifest, approved).unwrap();
    let result = plan(false, None);
    let xml = result["entitlements"].as_str().unwrap();
    assert!(xml.contains(
        "<key>com.apple.developer.applesignin</key><array><string>Default</string></array>"
    ));
    assert_eq!(xml.matches("<key>").count(), 1);
    for release in [false, true] {
        assert_eq!(build(release, true, None), staging);
    }
    for why in [
        build(false, false, None),
        build(true, false, None),
        build(true, false, Some("Example".into())),
        super::build_or_stamp_dev_host(root, &entry).unwrap_err(),
    ] {
        for detail in [
            "--unsigned",
            "provisioning profile",
            "Mac development",
            "Mac App Store",
            "Developer ID",
            r#"com.apple.developer.applesignin = ["Default"]"#,
        ] {
            assert!(why.contains(detail), "{why}");
        }
    }
    fs::write(
        module.join("module.contract"),
        "module:\n  requires device.icloud-documents\n  async read() -> string\n",
    )
    .unwrap();
    for (grant, container) in [
        (
            "device.icloud-documents iCloud.org.shared",
            "iCloud.org.shared",
        ),
        ("device.icloud-documents", "iCloud.test.probe"),
    ] {
        fs::write(&manifest, approved.replace("signin.apple", grant)).unwrap();
        let result = plan(false, None);
        let xml = result["entitlements"]
            .as_str()
            .expect("iCloud signing plan");
        for key in [
            "icloud-container-identifiers",
            "ubiquity-container-identifiers",
        ] {
            assert!(xml.contains(&format!("<key>com.apple.developer.{key}</key><array><string>{container}</string></array>")), "{xml}");
        }
        let overridden = plan(false, Some("org.example.alt".into()));
        assert_eq!(
            overridden["entitlements"],
            xml.replace("iCloud.test.probe", "iCloud.org.example.alt")
        );
        assert!(xml.contains("<string>CloudDocuments</string>"));
        assert!(xml.contains("<string>Development</string>"));
        assert_eq!(
            plan(true, None)["entitlements"],
            xml.replace("Development", "Production")
        );
        assert_eq!(build(true, true, None), staging);
        for why in [
            build(false, false, None),
            super::build_or_stamp_dev_host(root, &entry).unwrap_err(),
        ] {
            assert!(
                why.contains("--unsigned") && why.contains("iCloud Documents"),
                "{why}"
            );
        }
    }
    for documents in [false, true] {
        let mut grants = vec!["device.cloudkit"];
        if documents {
            grants.push("device.icloud-documents");
        }
        let requires = grants.join("\n  requires ");
        fs::write(
            module.join("module.contract"),
            format!("module:\n  requires {requires}\n  async read() -> string\n"),
        )
        .unwrap();
        grants[0] = "device.cloudkit iCloud.org.shared";
        fs::write(
            &manifest,
            approved.replace(
                "[\"signin.apple\"]",
                &serde_json::to_string(&grants).unwrap(),
            ),
        )
        .unwrap();
        let plan = plan(true, None);
        let xml = plan["entitlements"].as_str().unwrap();
        for value in ["CloudKit", "iCloud.org.shared", "Production"] {
            assert!(xml.contains(&format!("<string>{value}</string>")), "{xml}");
        }
        assert_eq!(xml.contains("CloudDocuments"), documents);
        assert_eq!(xml.contains("iCloud.test.probe"), documents);
        assert_eq!(xml.matches("icloud-services").count(), 1);
        assert!(build(false, false, None).contains("CloudKit"));
        assert_eq!(build(true, true, None), staging);
    }
}

#[test]
fn a_plan_names_the_signing_that_an_account_app_refuses() {
    let app = super::root().join("apps/notes/release");
    for identity in [None, Some("test".to_owned())] {
        let options = super::MacosBuildOptions {
            release: true,
            signing_identity: identity.clone(),
            ..Default::default()
        };
        let mut blockers = Vec::new();
        super::record_signing_plan(
            &mut serde_json::json!({}),
            &app,
            &options,
            false,
            &mut blockers,
        )
        .unwrap();
        assert_eq!(blockers.len(), usize::from(identity.is_some()));
        assert!(blockers.iter().all(|why| why.contains("--unsigned")));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_macos_account_refuses_identity_only_signing_before_staging() {
    let output = tempfile::NamedTempFile::new().unwrap();
    let options = super::MacosBuildOptions {
        release: true,
        signing_identity: Some("test".into()),
        out_dir: Some(output.path().into()),
        ..Default::default()
    };
    let dir = super::root().join("apps/notes/release");
    let why = super::build_app(&dir, &options).unwrap_err();
    assert!(
        why.contains("Sign-in unavailable") && why.contains("provisioning profile"),
        "{why}"
    );
    assert!(why.contains("--unsigned"), "{why}");
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_macos_account_requires_a_private_keychain_group() {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.swift");
    fs::write(
        &main,
        r#"
import Foundation
import Security

// Give the ad hoc probe a valid private group. Only its code signature should refuse it.
func SecTaskCopyValuesForEntitlements(
  _ task: SecTask, _ names: CFArray, _ error: UnsafeMutablePointer<Unmanaged<CFError>?>?
) -> CFDictionary? {
  ["com.apple.application-identifier": app] as CFDictionary
}
let id = "com.exact.notes"
let app = "PREFIX." + id
let allows = MacAccountSigning.privateGroup
precondition(!MacAccountSigning.allows(id))
precondition(allows(id, app, nil))
precondition(allows(id, app, [app]))
precondition(!allows(id, nil, nil))
precondition(!allows(id, "PREFIX.other." + id, nil))
precondition(!allows(id, app, ["PREFIX.shared", app]))
precondition(!allows(id, app, ["PREFIX.shared"]))
precondition(!allows(id, app, app))
"#,
    )
    .unwrap();
    let probe = dir.path().join("probe");
    let compiled = std::process::Command::new("xcrun")
        .args(["swiftc", "../../apple/auth/swift/AccountSigning.swift"])
        .arg(main)
        .arg("-o")
        .arg(&probe)
        .status()
        .unwrap();
    assert!(compiled.success());
    assert!(std::process::Command::new(probe)
        .status()
        .unwrap()
        .success());
}

/// The account startup's `startup` sources with the check `main`, as one program; none when they do not
/// compile.
#[cfg(target_os = "macos")]
fn account_check(
    dir: &std::path::Path,
    startup: &[std::path::PathBuf],
    main: &str,
) -> std::path::PathBuf {
    let plist = dir.join("Info.plist");
    let id =
        "<plist><dict><key>CFBundleIdentifier</key><string>com.exact.notes</string></dict></plist>";
    fs::write(&plist, id).unwrap();
    let probe = dir.join(main);
    let linker = ["-sectcreate", "__TEXT", "__info_plist"];
    let compiled = std::process::Command::new("xcrun")
        .args([
            "swiftc",
            "-whole-module-optimization",
            "tests/account/Doubles.swift",
        ])
        .arg(format!("tests/account/{main}.swift"))
        .args(startup)
        .args(linker.iter().flat_map(|arg| ["-Xlinker", arg]))
        .arg("-Xlinker")
        .arg(plist)
        .arg("-o")
        .arg(&probe)
        .status()
        .unwrap();
    assert!(compiled.success(), "{main}");
    probe
}

#[cfg(target_os = "macos")]
fn exits(probe: &std::path::Path, mode: &str) -> Option<i32> {
    let mut command = std::process::Command::new(probe);
    command.arg(mode).status().unwrap().code()
}

#[cfg(target_os = "macos")]
const STARTUP: &str = "../../apple/account-origin/swift/AccountStartup.swift";

#[cfg(target_os = "macos")]
#[test]
fn seeded_macos_account_retires_the_view_before_another_login() {
    let dir = tempfile::tempdir().unwrap();
    let path = editor_control(dir.path(), "", "");
    let source = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        source
            .replace(
                "epochAtZero: number,",
                "epochAtZero: number, firstDayOfWeek: number,",
            )
            .replace(
                r#"notes "/":"#,
                r#"notes "/" split width=320 minWidth=600:"#,
            ),
    )
    .unwrap();
    let mut config = super::MacosAppConfig::load(dir.path()).unwrap();
    let app = super::compile_presented_app(dir.path(), None, false).unwrap();
    let mut selected = app.select(&mut config, true);
    // Isolate the observer from the wake host in the window double.
    selected.clock = false;
    let (_, links) = super::emit_links(&selected);
    let start = links.find("@MainActor func placeMacPage(").unwrap();
    let (place, _) = links[start..].split_once("\n}").unwrap();
    let placement = dir.path().join("Placement.swift");
    let start = links.find("func openAppSession(").unwrap();
    let (_, clock) = links[start..].split_once("\n}\n").unwrap();
    let (clock, _) = clock
        .split_once("@inline(__always) func rearmAppClock(")
        .unwrap();
    fs::write(&placement, format!("import AppKit\n{place}\n}}\n{clock}\n")).unwrap();
    let probe = account_check(
        dir.path(),
        &[
            STARTUP.into(),
            placement,
            "swift/SidebarPage.swift".into(),
            "swift/ToolbarFrame.swift".into(),
        ],
        "Mount",
    );
    assert_eq!(exits(&probe, "unsigned"), Some(0));
    assert_eq!(exits(&probe, "swap"), Some(0));
    assert_eq!(exits(&probe, "keep-old-view"), Some(2));
}

/// Every window's page is gone before the origin may answer a change of login, and none goes back
/// to a place of the login that ended.
#[cfg(target_os = "macos")]
#[test]
fn seeded_macos_account_windows_leave_together() {
    let app = tempfile::tempdir().unwrap();
    restoring_editor(app.path(), r#"link href="/notes/42" target="_blank""#);
    let mut config = super::MacosAppConfig::load(app.path()).unwrap();
    let presented = super::compile_presented_app(app.path(), None, false).unwrap();
    let (_, links) = super::emit_links(&presented.select(&mut config, true));
    let start = links.find("let macRestoreWindows = true").unwrap();
    let end = links
        .find("@inline(__always) func saveMacWindows(")
        .unwrap();
    let records = format!("import AppKit\n{}", &links[start..end]);
    let [windows, mac] = ["AccountWindows.swift", "MacAccountWindows.swift"].map(|name| {
        let path = std::path::Path::new("../../apple/account-origin/swift").join(name);
        (name, fs::read_to_string(path).unwrap())
    });
    let sources = [windows, mac, ("Records.swift", records)];
    let gone = "    exact_account_origin_views_gone(origin)\n";
    let place = "      windows[id]?.url = \"/\"\n";
    for (mode, from, to, code) in [
        ("swap", "", "", Some(0)),
        ("restore", ", !waitingForLogin(raw)", "", Some(7)),
        (
            "restore",
            "  registry.appHandle = app.appHandle",
            "  guard app.appHandle != nil else { return }",
            Some(6),
        ),
        (
            "swap",
            "    left()\n",
            &*format!("    left()\n{gone}"),
            Some(2),
        ),
        ("swap", place, "", Some(3)),
        ("swap", "    if windows.isEmpty { finish() }\n", "", Some(4)),
        ("swap", "    sheets.forEach(endSheet)\n", "", Some(2)),
        (
            "swap",
            "    Self.registry()?.forgetRequests()\n",
            "",
            Some(2),
        ),
        (
            "swap",
            "    while let session = host.session, !host.retired {\n",
            "    guard let session = host.session else { return }\n    while true {\n",
            Some(5),
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut startup = vec![STARTUP.into(), "tests/account/Restore.swift".into()];
        let mut found = 0;
        for (name, source) in &sources {
            found += source.matches(from).count();
            startup.push(dir.path().join(name));
            fs::write(startup.last().unwrap(), source.replacen(from, to, 1)).unwrap();
        }
        assert!(from.is_empty() || found == 1, "{found} of {from:?}");
        let probe = account_check(dir.path(), &startup, "Windows");
        if from.is_empty() {
            assert_eq!(exits(&probe, "restore"), Some(0));
        }
        assert_eq!(exits(&probe, mode), code, "without {from:?}");
    }
}

#[test]
fn staged_bundle_declares_the_apps_languages() {
    use super::{compile_presented_app, MacosAppConfig};
    use serde_json::json;

    let work = tempfile::tempdir().unwrap();
    let app = work.path();
    let contents = app.join("Contents");
    fs::create_dir_all(contents.join("Resources")).unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  view:\n    text \"Shop\"\n",
    )
    .unwrap();
    let stage = |keys, expected: &[&str], preview_region: &str| {
        let doc = json!({
            "app": {"id": "com.example.shop", "name": "Shop"}, "lang": "de",
            "host": {"macos": {"infoPlist": keys}}
        });
        fs::write(app.join("app.json"), doc.to_string()).unwrap();
        let config = MacosAppConfig::load(app).unwrap();
        let presented = compile_presented_app(app, None, false).unwrap();
        presented.stage(app, &contents, &config).unwrap();
        let preview = app.join("Preview.plist");
        fs::write(&preview, crate::plist::render_info_plist(&config).unwrap()).unwrap();
        let staged = contents.join("Info.plist");
        let strings: String = expected
            .iter()
            .map(|tag| format!("<string>{tag}</string>"))
            .collect();
        let languages = format!("<key>CFBundleLocalizations</key><array>{strings}</array>");
        let xml = fs::read_to_string(&staged).unwrap();
        assert_eq!(xml.matches("<key>CFBundleLocalizations</key>").count(), 1);
        assert!(xml.contains(&languages), "{xml}");
        for (path, region) in [(&staged, expected[0]), (&preview, preview_region)] {
            let xml = fs::read_to_string(path).unwrap();
            let xml: String = xml.lines().map(str::trim).collect();
            let key = "<key>CFBundleDevelopmentRegion</key>";
            assert_eq!(xml.matches(key).count(), 1, "{xml}");
            assert!(
                xml.contains(&format!("{key}<string>{region}</string>")),
                "{xml}"
            );
        }
    };
    stage(json!({}), &["de"], "de");
    fs::create_dir(app.join("strings")).unwrap();
    for tag in ["en", "ja"] {
        fs::write(app.join(format!("strings/{tag}.json")), "{}").unwrap();
    }
    stage(json!({}), &["en", "ja"], "de");
    stage(
        json!({"CFBundleLocalizations": ["fr", "ja"]}),
        &["fr", "ja"],
        "fr",
    );
}

#[test]
fn seeded_an_app_sets_only_the_keys_that_the_mac_build_does_not_write() {
    use crate::{plist::render_plan_plist, MacosAppConfig};
    let app = |keys: serde_json::Value| {
        let doc = serde_json::json!({
            "app": {"id": "com.example.shop", "name": "Shop"}, "lang": "de",
            "protocol_handlers": [{"protocol": "shop", "url": "/open?u=%s"}],
            "host": {"macos": {
                "activationPolicy": "accessory", "infoPlist": keys,
                "appTransportSecurity": {
                    "allowsLocalNetworking": true,
                    "allowsArbitraryLoadsInWebContent": true
                },
                "workspace": {
                    "panes": ["a", "b"], "dividers": ["c"], "rows": "d",
                    "documentField": "e", "documentTitle": "f"
                },
                "document": {"name": "List", "type": "com.example.list", "extension": "list"}
            }}
        });
        MacosAppConfig::parse_json(&doc.to_string(), "shop")
    };
    let keys = serde_json::json!({
        "SKIncludeConsumableInAppPurchaseHistory": true, "Sdk": {"Limit": 3}
    });
    let plan = contract::compile("component App:\n  view:\n    text \"Shop\"\n").unwrap();
    let mut packages = exact_apple_tool::build::native_views::local::Packages::default();
    packages.callbacks.insert("shop-login".into());
    let config = app(keys.clone()).unwrap();
    let render = |languages: &[String]| {
        render_plan_plist(&config, true, &plan, &packages, Some("d"), true, languages).unwrap()
    };
    let region = "<key>CFBundleDevelopmentRegion</key>";
    let undeclared = render(&[]);
    assert!(undeclared.contains(&format!("{region}\n  <string>de</string>")));
    assert!(!undeclared.contains("CFBundleLocalizations"));
    let xml = render(&["en".into(), "ja".into()]);
    assert_eq!(xml.matches(region).count(), 1);
    let work = tempfile::tempdir().unwrap();
    let path = work.path().join("Info.plist");
    fs::write(&path, xml).unwrap();
    let json = std::process::Command::new("/usr/bin/plutil")
        .args(["-convert", "json", "-o", "-"])
        .arg(&path)
        .output()
        .unwrap();
    let written: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    let written = written.as_object().unwrap();
    for (key, value) in keys.as_object().unwrap() {
        assert_eq!(written.get(key), Some(value));
    }
    for wrong in ["true", r#"{"allowsLocalNetwork":true}"#] {
        let doc = format!(r#"{{"host":{{"macos":{{"appTransportSecurity":{wrong}}}}}}}"#);
        let error = MacosAppConfig::parse_json(&doc, "shop").unwrap_err();
        assert!(error.contains("host.macos.appTransportSecurity"), "{error}");
    }
    assert_eq!(
        written["NSAppTransportSecurity"],
        serde_json::json!({
            "NSAllowsLocalNetworking": true,
            "NSAllowsArbitraryLoadsInWebContent": true
        })
    );
    assert!(written.len() > 18, "{written:?}");
    assert_eq!(written["CFBundleDevelopmentRegion"], "en");
    // An app's own list of languages replaces the derived one before rendering.
    let localizations = "CFBundleLocalizations";
    assert_eq!(written[localizations], serde_json::json!(["en", "ja"]));
    let fixed = |key: &&String| *key != localizations && keys.get(key).is_none();
    for key in written.keys().filter(fixed) {
        let error = app(serde_json::json!({(key.clone()): "x"})).err();
        assert!(error.is_some(), "an app can replace {key}");
    }
}

#[test]
fn app_group_checks_the_team_reported_by_codesign() {
    let verify = |output: &str| super::plan::verify_team("ABC1234567.shared", output);
    verify("Identifier=test.probe\nTeamIdentifier=ABC1234567\nSealed Resources=none").unwrap();
    for output in [
        "TeamIdentifier=XYZ1234567",
        "Signature=adhoc\nTeamIdentifier=not set",
        "",
    ] {
        assert!(verify(output).is_err());
    }
}

#[test]
fn a_macos_account_picture_reports_its_size_to_the_account_view() {
    use super::{compile_presented_app, emit_links, root, MacosAppConfig};
    let dir = tempfile::tempdir().unwrap();
    let notes = root().join("apps/notes/release");
    let json = fs::read(notes.join("app.json")).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_slice(&json).unwrap();
    manifest["host"]["macos"]["pictureCache"] = serde_json::json!({"sources": ["whoAmI"]});
    fs::write(dir.path().join("app.json"), manifest.to_string()).unwrap();
    let source = fs::read_to_string(notes.join("app.contract"))
        .unwrap()
        .replace("whoAmI() -> Profile", "whoAmI() -> Image")
        .replace(" as shape Profile else empty(subject=\"\")", "")
        .replace(
            "if current(profile) && profile.subject == account.subject:",
            "if current(profile):",
        )
        .replace(
            "text `Profile ${profile.subject}`",
            "image profile.src alt=\"Profile\" width=40 height=40",
        );
    fs::write(dir.path().join("app.contract"), source).unwrap();
    let app = compile_presented_app(dir.path(), None, false).unwrap();
    let mut config = MacosAppConfig::load(dir.path()).unwrap();
    let (header, swift) = emit_links(&app.select(&mut config, true));
    assert!(header.contains("exact_account_view_image_sizes("));
    assert!(swift.contains("entries.picture = store.receive"));
    assert!(!swift.contains("exact_origin_view_"));
    assert!(swift.contains("entries.keptPictures = keptSourcePictures()"));
}

/// @ref LLP 1016.004 D8
#[test]
fn only_a_live_read_links_the_protocol_of_a_reply() {
    use super::{
        compile_presented_app, host_sources, root, select::select_for_plan, MacosAppConfig,
    };

    let config = MacosAppConfig::defaults_for("News");
    let account = root().join("apps/notes/release");
    let account = compile_presented_app(&account, None, false).unwrap();
    for live in ["", "  live\n"] {
        let news = format!(
            "source news() -> string:\n  url \"https://news.example/now\"\n{live}component App:\n  resource now = news() else empty()\n  view:\n    text now\n"
        );
        let news = contract::compile(&news).unwrap();
        let news = select_for_plan(&news, &config, true);
        assert_eq!(news.live_reads, !live.is_empty());
        let mut signed_in = account.select(&mut config.clone(), true);
        signed_in.live_reads = news.live_reads;
        for (selected, own, other) in [
            (news, "CarrierProtocol", "AccountOriginProtocol"),
            (signed_in, "AccountOriginProtocol", "CarrierProtocol"),
        ] {
            let sources = host_sources(&selected, std::path::Path::new(""), false);
            let has = |name| sources.iter().any(|p| p.ends_with(format!("{name}.swift")));
            assert!(!has(other), "{own}");
            assert_eq!([has(own), has("ReplyProtocol")], [selected.live_reads; 2]);
            #[cfg(target_os = "macos")]
            if selected.live_reads {
                super::tests::typecheck_sources(&config, selected, None);
            }
        }
    }
}

#[test]
fn account_actor_accepts_several_windows() {
    use super::compile_presented_app;
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    let path = editor_with(dir, "draftText = \"again\"");
    let manifest = dir.join("app.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    json["dataActor"] = serde_json::json!({"scope":"session-reset","sources":["visit"]});
    fs::write(manifest, json.to_string()).unwrap();
    fs::write(
        dir.join("app.ts"),
        "let n = 0; export function visit(draft: string): number { return ++n }",
    )
    .unwrap();
    let source = fs::read_to_string(&path).unwrap()
        .replace("  resource account =", "  resource visits = visit(draftText) as shape number else empty()\n  resource account =")
        .replace("    column gap=8:", "    column gap=8:\n      text visits.toString()");
    fs::write(&path, &source).unwrap();
    let compiled = compile_presented_app(dir, None, false).unwrap();
    assert!(compiled.account.is_some());
    let mut config = super::MacosAppConfig::load(dir).unwrap();
    let mut selected = compiled.select(&mut config, false);
    selected.archive_plan.data_actor = vec!["visit".into()];
    assert!(!super::host_sources(&selected, dir, false)
        .iter()
        .any(|p| p.ends_with("ActorHTTP.swift")));
    fs::write(
        dir.join("app.ts"),
        r#"import { fetch } from "exact:fetch"
export const grants = "net.fetch https://chat.example.com"
export async function visit(draft: string): Promise<number> {
  const reply = await fetch("https://chat.example.com/chat", {})
  await reply.body.cancel()
  return reply.status
}"#,
    )
    .unwrap();
    for release in [false, true] {
        let bytes = crate::calls::compile_mapped(
            &compiled.plan,
            dir,
            Some(&compiled.map),
            &config,
            crate::select::Session::Account,
            release,
            None,
        )
        .unwrap()
        .ibc;
        assert!(exact_apple_tool::build::app_http(bytes.as_deref()));
        let manifest = contract::Manifest::read(dir).unwrap();
        super::admit_manifest(manifest, &compiled.plan, false, true, false, release).unwrap();
    }
    fs::write(
        path,
        source.replace(
            "draftText = \"again\"",
            "openWindow(path(\"notes\"), reuse=false)",
        ),
    )
    .unwrap();
    for release in [false, true] {
        compile_presented_app(dir, None, release).unwrap();
    }
}

#[test]
fn window_records_use_the_collection_view() {
    for (fixture, prefix) in [
        ("fixtures/local", "exact_origin_view_"),
        ("release", "exact_account_view_"),
    ] {
        check_collection_records(fixture, prefix);
    }
}

fn check_collection_records(fixture: &str, prefix: &str) {
    use super::{compile_presented_app, emit_links, MacosAppConfig};
    let app = tempfile::tempdir().unwrap();
    let notes = super::root().join("apps/notes").join(fixture);
    fs::copy(notes.join("app.json"), app.path().join("app.json")).unwrap();
    let source = fs::read_to_string(notes.join("app.contract")).unwrap();
    let mut config = MacosAppConfig::load(app.path()).unwrap();
    for marker in ["", " restore"] {
        let opened = r#"state opened = """#;
        fs::write(
            app.path().join("app.contract"),
            source.replace(opened, &format!("{opened}{marker}")),
        )
        .unwrap();
        let presented = compile_presented_app(app.path(), None, false).unwrap();
        for release in [false, true] {
            let selected = presented.select(&mut config, release);
            let (header, swift) = emit_links(&selected);
            let linked = !marker.is_empty();
            assert_eq!(swift.contains("class MacWindowRecord:"), linked);
            for call in ["export_nav", "restore_nav"] {
                let name = format!("{prefix}{call}");
                assert_eq!(header.contains(&name), linked);
                assert_eq!(swift.contains(&name), linked);
            }
        }
    }
}

#[test]
fn a_local_macos_collection_shares_its_writer_only_for_unnamed_windows() {
    use super::{compile_presented_app, emit_links, MacosAppConfig};
    let dir = tempfile::tempdir().unwrap();
    let notes = super::root().join("apps/notes/fixtures/local");
    fs::copy(notes.join("app.json"), dir.path().join("app.json")).unwrap();
    let path = dir.path().join("app.contract");
    let source = fs::read_to_string(notes.join("app.contract")).unwrap();
    let mut config = MacosAppConfig::load(dir.path()).unwrap();
    for (action, control, several) in [
        ("", "", Some(false)),
        ("", r#"link "New" href="/" target="_blank""#, Some(true)),
        (
            "  action newNote:\n    openWindow(path(\"library\"), reuse=false)\n",
            r#"button "New" press=newNote"#,
            Some(true),
        ),
        ("", r#"link "New" href="/" target="editor""#, None),
    ] {
        let library = source.replace(
            "  view:\n    column gap=8:",
            &format!("{action}  view:\n    column gap=8:\n      {control}"),
        );
        fs::write(&path, format!("routes nav:\n  library \"/\"\n{library}")).unwrap();
        let compiled = contract::compile_path_collection_mapped(&path).unwrap();
        let admission = crate::admit::admit_collection(&compiled);
        let Some(several) = several else {
            let error = admission.unwrap_err();
            assert!(
                error.contains("notes") && error.contains("target=\"_blank\""),
                "{error}"
            );
            continue;
        };
        admission.unwrap();
        let presented = compile_presented_app(dir.path(), None, false).unwrap();
        for release in [false, true] {
            let selected = presented.select(&mut config, release);
            let (header, swift) = emit_links(&selected);
            assert_eq!(selected.archive_plan.account_windows, several);
            assert_eq!(header.contains("exact_origin_view_join"), several);
            assert_eq!(header.contains("exact_origin_view_matches_target"), several);
            assert!(!header.contains("exact_origin_view_unnamed"));
            assert_eq!(swift.contains("MacOriginWindows"), several);
            assert_eq!(
                swift.contains("exact_origin_view_take_window_intent"),
                several
            );
            assert!(!swift.contains("exact_account_origin_open_window"));
        }
    }
}

#[test]
fn a_source_served_macos_collection_still_requires_one_window() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app.contract");
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"org.example.products","name":"Products"}}"#,
    )
    .unwrap();
    fs::write(
        &path,
        r#"type Product = { id: number }
source products() -> Product[]:
  url "https://products.example/items"
collection items: Product key id from products():
  order (id)
routes nav:
  library "/"
component Products:
  view:
    column:
      link "New" href="/" target="_blank"
      list virtualized=true height=240 estimated-item-height=48:
        for item in items:
          row height=48:
            text item.id
"#,
    )
    .unwrap();
    let compiled = contract::compile_path_collection_mapped(&path).unwrap();
    let error = crate::admit::admit_collection(&compiled).unwrap_err();
    assert!(
        error.contains("items") && error.contains("one window"),
        "{error}"
    );
}

#[path = "../tests/account/controls.rs"]
mod controls;
