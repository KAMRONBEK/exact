use super::{fs, repo_root, xctest, Path};
use exact_apple_tool::simulator::Simulator;

#[path = "scanner.rs"]
mod scanner;
#[path = "still.rs"]
mod still;

pub(super) fn check_keychain_sections(
    executable: &Path,
    expected: &[(&str, usize)],
) -> exact_apple_tool::Result<()> {
    let bytes = fs::read(executable)?;
    let commands = exact_apple_tool::sdk_tool(
        "xcrun",
        &exact_apple_tool::strings(&["otool", "-l", executable.to_str().unwrap()]),
    )?;
    let fields: Vec<_> = commands.split_whitespace().collect();
    for name in ["__entitlements", "__ents_der"] {
        let section = fields
            .windows(10)
            .find(|entry| entry[..4] == ["sectname", name, "segname", "__TEXT"])
            .unwrap_or_else(|| panic!("missing Simulator section {name}"));
        assert_eq!((section[6], section[8]), ("size", "offset"));
        let size = usize::from_str_radix(section[7].trim_start_matches("0x"), 16).unwrap();
        let offset = section[9].parse::<usize>().unwrap();
        let data = &bytes[offset..offset + size];
        for &(value, count) in expected {
            assert_eq!(
                data.windows(value.len())
                    .filter(|s| *s == value.as_bytes())
                    .count(),
                count,
                "{name} in {}: {value}",
                executable.display()
            );
        }
    }
    Ok(())
}

#[test]
#[ignore = "links the recording widget for Simulator"]
fn widget_links_shared_keychain_groups_in_both_sections() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::build::{build_path, Options};
    let fixture = repo_root().join("modules/packages/media/tests/record-control");
    let app = tempfile::tempdir()?;
    let source = app.path().join("app.contract");
    fs::copy(fixture.join("app.contract"), &source)?;
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(fixture.join("app.json"))?)?;
    let shared = "org.example.signin";
    manifest["host"]["ios"]["keychainGroups"] = serde_json::json!([shared]);
    fs::write(app.path().join("app.json"), manifest.to_string())?;
    let options = Options {
        simulator: true,
        development: true,
        reference: false,
    };
    let product = build_path(options, "widget-keychain", &source, true)?;
    let executable = product
        .bundle
        .join("PlugIns/ExactWidgets.appex/ExactWidgets");
    let id = format!("{}.widgets", product.identifier);
    check_keychain_sections(&executable, &[(&id, 2), (shared, 1)])
}

pub(super) fn check_native_fixture(
    name: &str,
    contract: &str,
    test: &str,
    source: &str,
) -> exact_apple_tool::Result<()> {
    check_fixture_on(Simulator::named, name, contract, test, source)
}

pub(super) fn check_fixture_on(
    device: fn(&str) -> exact_apple_tool::Result<Simulator>,
    name: &str,
    contract: &str,
    test: &str,
    source: &str,
) -> exact_apple_tool::Result<()> {
    use exact_apple_tool::build;
    let product = build::build_app_core_from(
        build::Options {
            simulator: true,
            development: false,
            reference: false,
        },
        name,
        &repo_root().join("apple/tool/tests").join(contract),
    )?;
    check_product_on(device, name, &product, test, source)
}

fn check_product_on(
    device: fn(&str) -> exact_apple_tool::Result<Simulator>,
    name: &str,
    product: &exact_apple_tool::build::Product,
    test: &str,
    source: &str,
) -> exact_apple_tool::Result<()> {
    let mut device = device(&format!("{name}-{}", std::process::id()))?;
    let result = device.install(product).and_then(|()| {
        let source = source.replace("PRODUCT_IDENTIFIER", &product.identifier);
        xctest::run_xctest(&device, test, &source)
    });
    device.delete()?;
    result
}

#[test]
#[ignore = "fits a row of actions on an owned iOS simulator"]
fn fit_actions_tracks_width_and_text_size() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{build::native_views::local, run, run_swift, strings};

    let app = tempfile::tempdir()?;
    for (name, content) in exact_module_schema::local::install::files("fit-actions")? {
        let file = app.path().join("modules/fit-actions").join(name);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, content)?;
    }
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"example.actions","name":"Actions"},"packages":["local/fit-actions"]}"#,
    )?;
    let entry = app.path().join("app.contract");
    fs::copy(
        repo_root().join("modules/schema/src/local/install/fit-actions/row.contract"),
        &entry,
    )?;
    let compiled =
        contract::compile_path_for_build(&entry, Default::default(), Some("ios")).unwrap();
    let plan = compiled.compiled.0.unwrap().0;
    let out = app.path();
    let sdk = run(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )?;
    let triple = "arm64-apple-ios17.0-simulator";
    local::ios(&plan, out)?.attach(
        &local::Build {
            out,
            cache: out,
            resources: out,
            sdk: sdk.trim(),
            sdk_name: "iphonesimulator",
            triple,
            has_exact_modules: false,
        },
        &mut vec![],
    )?;
    let probe = app.path().join("layout");
    let module = app.path().join("modules/fit-actions");
    let mut args = strings(&[
        "--sdk",
        "iphonesimulator",
        "swiftc",
        "-swift-version",
        "6",
        "-target",
        triple,
        "-I",
        out.to_str().unwrap(),
        "-L",
        out.to_str().unwrap(),
        "-lExactAppModules",
        "-lExactModules",
    ]);
    args.extend(
        [
            out.join("LocalFitActionsBindings.swift"),
            module.join("apple/Provider.swift"),
            repo_root().join("apple/tool/tests/native_views/ActionLayout.swift"),
        ]
        .map(|path| path.display().to_string()),
    );
    args.extend(["-o".into(), probe.display().to_string()]);
    run_swift(&args, out)?;
    let mut device = Simulator::named("fit-actions")?;
    let result = device.run_probe(&probe);
    device.delete()?;
    let output = result?;
    assert!(
        output.status.success() && output.stdout.starts_with(b"passed"),
        "{output:?}"
    );
    Ok(())
}

#[test]
#[ignore = "taps and selects a sentence on an owned iOS simulator"]
fn a_reading_keeps_its_base_selectable() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{run_swift, simulator::simctl, strings};

    let app = tempfile::tempdir()?;
    for (name, content) in exact_module_schema::local::install::files("reading-text")? {
        let file = app.path().join("modules/reading-text").join(name);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, content)?;
    }
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"example.reading","name":"Reading"},"packages":["local/reading-text"]}"#,
    )?;
    let entry = app.path().join("app.contract");
    fs::copy(
        repo_root().join("modules/schema/src/local/install/reading-text/sentence.contract"),
        &entry,
    )?;
    let product = exact_apple_tool::build::build_simulator_app("reading-text", &entry)?;
    let out = product.bundle.parent().unwrap();
    let probe = app.path().join("layout");
    let module = app.path().join("modules/reading-text");
    let mut args = strings(&[
        "--sdk",
        "iphonesimulator",
        "swiftc",
        "-swift-version",
        "6",
        "-target",
        "arm64-apple-ios17.0-simulator",
        "-I",
        out.to_str().unwrap(),
        "-L",
        out.to_str().unwrap(),
        "-lExactAppModules",
        "-lExactModules",
    ]);
    args.extend(
        [
            out.join("LocalReadingTextBindings.swift"),
            module.join("apple/Reading.swift"),
            module.join("apple/ReadingFont.swift"),
            module.join("ios/ReadingView.swift"),
            repo_root().join("apple/tool/tests/native_views/ReadingLayout.swift"),
        ]
        .map(|path| path.display().to_string()),
    );
    args.extend(["-o".into(), probe.display().to_string()]);
    run_swift(&args, out)?;
    let mut device = Simulator::named("reading-text")?;
    device.install(&product)?;
    let output = device.run_probe(&probe)?;
    assert!(
        output.status.success() && output.stdout.starts_with(b"passed"),
        "{output:?}"
    );
    assert_eq!(simctl(&["pbpaste", &device.id])?, "今空欄空欄む");
    let source = include_str!("Readings.swift").replace("PRODUCT_IDENTIFIER", &product.identifier);
    xctest::run_xctest(&device, "testReadings", &source)?;
    assert_eq!(simctl(&["pbpaste", &device.id])?, "東京");
    device.delete()
}

#[test]
#[ignore = "reads the last line under a floating bar in an owned iOS simulator"]
fn a_reader_keeps_the_last_line_clear_of_a_bar() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "reader-bar",
        "reader/bar.contract",
        "testBar",
        include_str!("../reader/Bar.swift"),
    )
}

#[test]
#[ignore = "checks WebKit viewport units and scroll indicators on an owned iOS simulator"]
fn a_reader_keeps_its_viewport_range_under_a_bar() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{run_swift, strings};
    let out = tempfile::tempdir()?;
    let probe = out.path().join("insets");
    let view = out.path().join("ExactWebView.swift");
    let source =
        fs::read_to_string(repo_root().join("modules/packages/webview/swift/ExactWebView.swift"))?;
    let mut device = Simulator::named("reader-insets")?;
    // Exercise the scroll view alone on a simulator that also has obscuredContentInsets.
    let legacy = source.replace("iOS 26.0", "iOS 99.0");
    assert_ne!(legacy, source);
    for code in [source, legacy] {
        fs::write(&view, code)?;
        run_swift(
            &strings(&[
                "--sdk",
                "iphonesimulator",
                "swiftc",
                "-swift-version",
                "6",
                "-target",
                "arm64-apple-ios17.0-simulator",
                "-D",
                "DOCUMENT_READER",
                "-D",
                "READER_EDGES",
                view.to_str().unwrap(),
                "apple/tool/tests/reader/Insets.swift",
                "-o",
                probe.to_str().unwrap(),
            ]),
            out.path(),
        )?;
        let output = device.run_probe(&probe)?;
        assert!(
            output.status.success() && output.stdout.starts_with(b"passed"),
            "{output:?}"
        );
    }
    device.delete()
}

#[test]
#[ignore = "taps links in a scripted document on an owned iOS simulator"]
fn a_reader_reports_only_a_tapped_link() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "reader-taps",
        "reader/taps.contract",
        "testLinks",
        include_str!("../reader/Taps.swift"),
    )
}

#[test]
#[ignore = "reads the documents of an app in an owned iOS simulator"]
fn a_reader_shows_the_documents_of_an_app() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "reader",
        "reader/app.contract",
        "testReader",
        include_str!("../reader/Observe.swift"),
    )
}

#[test]
#[ignore = "reads a WebKit selection and the clipboard in an owned simulator"]
fn a_reader_action_reads_the_current_document() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{run_swift, simulator::simctl, strings};
    let out = tempfile::tempdir()?;
    let probe = out.path().join("reader");
    run_swift(
        &strings(&[
            "--sdk",
            "iphonesimulator",
            "swiftc",
            "-swift-version",
            "6",
            "-target",
            "arm64-apple-ios17.0-simulator",
            "-D",
            "DOCUMENT_READER",
            "modules/packages/webview/swift/ExactWebView.swift",
            "apple/reader/ReaderSelection.swift",
            "apple/tool/tests/reader/Selection.swift",
            "-o",
            probe.to_str().unwrap(),
        ]),
        out.path(),
    )?;
    let mut device = Simulator::named("r1-reader-select")?;
    let output = device.run_probe(&probe);
    let copied = simctl(&["pbpaste", &device.id]);
    device.delete()?;
    let output = output?;
    assert!(
        output.status.success() && output.stdout.starts_with(b"passed"),
        "{output:?}"
    );
    assert_eq!(copied?, "あの本を読む。");
    Ok(())
}

#[test]
#[ignore = "chooses an action from the system selection menu in an owned simulator"]
fn a_reader_menu_keeps_copy_and_look_up() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "r1-reader-select",
        "reader/menu.contract",
        "testReaderSelection",
        include_str!("../reader/Menu.swift"),
    )
}

#[test]
#[ignore = "opens the system dictionary of an owned iOS simulator"]
fn the_system_dictionary_closes_with_its_route() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "dictionary",
        "../../../modules/packages/dictionary/tests/words/app.contract",
        "testLookUp",
        include_str!("../../../../modules/packages/dictionary/tests/words/Observe.swift"),
    )
}

#[test]
#[ignore = "types into the fields of an account app on an owned iOS simulator"]
fn an_app_with_an_origin_limits_its_fields() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::build;
    let product = build::build_app_from(
        build::Options {
            simulator: true,
            development: false,
            reference: false,
        },
        "account-limits",
        &repo_root().join("apple/tool/tests/account_limits/app.contract"),
    )?;
    check_product_on(
        Simulator::named,
        "account-limits",
        &product,
        "testLimits",
        include_str!("../account_limits/Observe.swift"),
    )
}

#[test]
#[ignore = "moves an app-supplied position on an owned iOS simulator"]
fn map_position_moves_without_the_camera() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::build;
    let name = "d-maps-position";
    let product = build::build_app_core_from(
        build::Options {
            simulator: true,
            development: false,
            reference: false,
        },
        name,
        &repo_root().join("modules/packages/maps/tests/places/user.contract"),
    )?;
    let plist = exact_apple_tool::run(
        "plutil",
        &[
            "-p".into(),
            product.bundle.join("Info.plist").display().to_string(),
        ],
    )?;
    assert!(!plist.contains("NSLocation"), "{plist}");
    check_product_on(
        Simulator::fresh_named,
        name,
        &product,
        "testPosition",
        include_str!("../../../../modules/packages/maps/tests/places/Position.swift"),
    )
}

#[test]
#[ignore = "presses a cluster and a point on an owned iOS simulator"]
fn map_points_open_a_cluster_and_send_the_place_id() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "d-maps-points-apple",
        "../../../modules/packages/maps/tests/places/points.contract",
        "testMapPoints",
        include_str!("../../../../modules/packages/maps/tests/places/Observe.swift"),
    )
}

#[test]
#[ignore = "drags a MapKit view on an owned iOS simulator"]
fn map_reports_a_pan_and_a_camera_change_across_the_date_line() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "map-camera",
        "../../../modules/packages/maps/tests/places/app.contract",
        "testMapCamera",
        include_str!("../../../../modules/packages/maps/tests/places/Observe.swift"),
    )
}

#[test]
#[ignore = "answers the paste prompts of an owned iOS simulator"]
fn a_press_reads_the_clipboard_after_the_person_allows_it() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "clipboard-read",
        "../../../modules/packages/clipboard/tests/paste/app.contract",
        "testPaste",
        include_str!("../../../../modules/packages/clipboard/tests/paste/Observe.swift"),
    )
}

#[test]
#[ignore = "copies addresses for a menu on an owned iOS simulator"]
fn a_menu_finds_an_address_without_a_paste_prompt() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "clipboard-article",
        "../../../modules/packages/clipboard/tests/article/app.contract",
        "testArticle",
        include_str!("../../../../modules/packages/clipboard/tests/article/Observe.swift"),
    )
}

#[test]
#[ignore = "copies on an owned iOS simulator, and looks at the forms from another app"]
fn another_app_finds_each_form_of_a_copy() -> exact_apple_tool::Result<()> {
    check_clipboard_copy("testCopies")
}

#[test]
#[ignore = "copies in another app on an owned iOS simulator"]
fn a_page_follows_what_the_clipboard_holds_without_a_question() -> exact_apple_tool::Result<()> {
    check_clipboard_copy("testKinds")
}

fn check_clipboard_copy(test: &str) -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "clipboard-copy",
        "../../../modules/packages/clipboard/tests/copy/app.contract",
        test,
        include_str!("../../../../modules/packages/clipboard/tests/copy/Observe.swift"),
    )
}

#[test]
#[ignore = "copies a PNG from app.ts on an owned iOS simulator"]
fn a_refused_png_leaves_the_copied_picture_in_place() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "clipboard-picture",
        "../../../modules/packages/clipboard/tests/picture/app.contract",
        "testPicture",
        include_str!("../../../../modules/packages/clipboard/tests/picture/Observe.swift"),
    )
}

#[test]
#[ignore = "waits for a copied text to expire on an owned iOS simulator"]
fn a_copied_code_expires() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "clipboard-code",
        "../../../modules/packages/clipboard/tests/code/app.contract",
        "testCode",
        include_str!("../../../../modules/packages/clipboard/tests/code/Observe.swift"),
    )
}

#[test]
#[ignore = "answers Face ID prompts on an owned iOS simulator"]
fn face_id_answers_reach_the_app() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "local-auth",
        "../../../modules/packages/local-auth/tests/unlock/app.contract",
        "testUnlock",
        include_str!("../../../../modules/packages/local-auth/tests/unlock/Unlock.swift"),
    )
}

#[test]
#[ignore = "turns a background refresh on and off on an owned iOS simulator"]
fn a_switch_reaches_the_scheduler_of_the_app() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "background-feeds",
        "../../../modules/packages/background/tests/feeds/app.contract",
        "testFollow",
        include_str!("../../../../modules/packages/background/tests/Follow.swift"),
    )
}

#[test]
#[ignore = "plays a sound on an owned iOS simulator"]
fn the_level_of_a_playing_sound_reaches_the_app() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "playback-level",
        "../../../modules/packages/media/tests/playback/app.contract",
        "testLevel",
        include_str!("../../../../modules/packages/media/tests/playback/Observe.swift"),
    )
}

#[test]
fn seeded_map_registration_requires_a_placed_view_and_its_schema() {
    use exact_apple_tool::build::native_views::local;
    let dir = repo_root().join("modules/packages/maps/tests/places");
    let mut placed = contract::compile_path(&dir.join("app.contract")).unwrap();
    let hello = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    for provider in [local::ios, local::macos] {
        let packages = provider(&placed, &dir).unwrap();
        assert!(packages.views && packages.selected() && !packages.calls);
        assert!(packages.purposes.is_empty());
        assert!(!provider(&hello, &dir).unwrap().selected());
    }
    use exact_module_schema::{local as schema, Target};
    let user = contract::compile_path(&dir.join("user.contract")).unwrap();
    for target in [Target::Ios, Target::Macos] {
        let markers = schema::inspect(&dir, &placed, target).unwrap();
        let positions = schema::inspect(&dir, &user, target).unwrap();
        assert!(positions.grants.is_empty());
        assert!(markers
            .check(&positions)
            .unwrap_err()
            .contains(&format!("{}/user", schema::MAPS)));
        positions.check(&markers).unwrap();
    }
    let missing = tempfile::tempdir().unwrap();
    let error = schema::apple_provider(
        &dir,
        Target::Ios,
        &placed,
        schema::MAPS_PROVIDER,
        missing.path(),
        (
            exact_pkg_media::schema,
            exact_pkg_notifications::schema,
            exact_pkg_in_app_browser::schema,
            exact_pkg_clipboard::schema,
            exact_pkg_contacts::schema,
            exact_pkg_device::schema,
            exact_pkg_local_auth::schema,
            exact_pkg_local_network::schema,
            exact_pkg_location::schema,
            exact_pkg_sign_in::schema,
            exact_pkg_passkeys::schema,
            exact_pkg_photos::schema,
            exact_pkg_background::schema,
        ),
    )
    .err()
    .unwrap();
    assert!(error.message.contains(schema::MAPS) && error.message.contains("MapProvider.swift"));
    placed.views[0].extension = placed.views[0].tag;
    for provider in [local::ios, local::macos] {
        assert!(provider(&placed, &dir).err().unwrap().contains("Recompile"));
    }
}

#[test]
#[ignore = "compiles the MapKit projection against the generated Swift types"]
fn map_viewport_bounds_and_invalid_geometry() -> exact_apple_tool::Result<()> {
    map_window("points.contract", "Viewport.swift")
}

#[test]
#[ignore = "moves the position annotation in a MapKit window"]
fn map_user_window() -> exact_apple_tool::Result<()> {
    map_window("position.contract", "Position.swift")
}

fn map_window(contract: &str, test: &str) -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{build::native_views::local, run, run_swift, strings};
    let package = repo_root().join("modules/packages/maps");
    let app = package.join("tests/places");
    let plan = contract::compile_path(&app.join(contract)).unwrap();
    let temp = tempfile::tempdir()?;
    let out = temp.path();
    let sdk = run("xcrun", &strings(&["--sdk", "macosx", "--show-sdk-path"]))?;
    let ctx = local::Build {
        out,
        cache: out,
        resources: out,
        sdk: &sdk,
        sdk_name: "macosx",
        triple: "arm64-apple-macos14",
        has_exact_modules: false,
    };
    local::macos(&plan, &app)?.attach(&ctx, &mut vec![])?;
    let bin = out.join("viewport");
    let mut args = strings(&[
        "swiftc",
        "-parse-as-library",
        "-swift-version",
        "6",
        "-I",
        out.to_str().unwrap(),
        "-L",
        out.to_str().unwrap(),
        "-lExactAppModules",
        "-lExactModules",
        out.join("ExactMapsBindings.swift").to_str().unwrap(),
    ]);
    let user = exact_module_schema::local::maps::Level::of(&plan).has_user();
    for file in ["MapProvider", "MapLayers", "MapPoints", "MapUser"] {
        let name = format!("{file}.swift");
        // The build writes the sources that it changes for a position beside the bindings.
        let staged = out.join(&name);
        if staged.exists() {
            args.push(staged.display().to_string());
        } else if user || file != "MapUser" {
            args.push(package.join("swift").join(name).display().to_string());
        }
    }
    args.extend(strings(&[
        package.join("tests").join(test).to_str().unwrap(),
        "-o",
        bin.to_str().unwrap(),
    ]));
    run_swift(&args, out)?;
    run(
        bin.to_str().unwrap(),
        &[package.join("tests").to_string_lossy().into_owned()],
    )?;
    Ok(())
}

#[test]
#[ignore = "compiles the MapKit provider for every kind of map"]
fn a_map_links_only_what_it_places() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{build::native_views::local, run, strings};
    let app = repo_root().join("modules/packages/maps/tests/places");
    let sdk = run("xcrun", &strings(&["--sdk", "macosx", "--show-sdk-path"]))?;
    let link = |contract: &str| -> exact_apple_tool::Result<(String, String)> {
        let temp = tempfile::tempdir()?;
        let out = temp.path();
        let ctx = local::Build {
            out,
            cache: out,
            resources: out,
            sdk: &sdk,
            sdk_name: "macosx",
            triple: "arm64-apple-macos14",
            has_exact_modules: false,
        };
        let plan = contract::compile_path(&app.join(contract)).unwrap();
        local::macos(&plan, &app)?.attach(&ctx, &mut vec![])?;
        let library = out.join("libExactMaps.a").display().to_string();
        Ok((
            fs::read_to_string(out.join("ExactMapsBindings.swift"))?,
            run("nm", &[library])?,
        ))
    };
    let camera = link("camera.contract")?;
    assert!(!camera.0.contains("MapPolyline"));
    let layers = link("app.contract")?;
    assert!(layers.0.contains("typealias MapSurface = MapLayers"));
    let user = link("user.contract")?;
    let points = link("points.contract")?;
    let both = link("position.contract")?;
    let points_only = ["MapPoints", "MapFilter", "PointFile", "DotView"];
    let user_only = ["MapUser", "8Position"];
    for (names, with, without) in [
        (
            &points_only[..],
            [&points, &both],
            [&camera, &layers, &user],
        ),
        (&user_only[..], [&user, &both], [&camera, &layers, &points]),
    ] {
        for name in names {
            assert!(with.iter().all(|map| map.1.contains(name)), "{name}");
            let absent = |map: &&(String, String)| !map.0.contains(name) && !map.1.contains(name);
            assert!(without.iter().all(absent), "{name}");
        }
    }
    Ok(())
}

#[test]
#[ignore = "animates an app-owned view on an owned iOS simulator"]
fn a_mounted_view_can_animate_a_changed_prop() -> exact_apple_tool::Result<()> {
    let app = tempfile::tempdir()?;
    fs::create_dir_all(app.path().join("modules/apple"))?;
    fs::write(
        app.path().join("app.json"),
        r#"{"name":"Motion","app":{"id":"dev.exact.motion","name":"Motion"},"modules":["motion-panel"]}"#,
    )?;
    let source = app.path().join("app.contract");
    fs::write(
        &source,
        r#"component App:
  state right = false
  action move(text: string):
    right = !right
  view:
    main:
      column align-items="flex-start":
        motion-panel moved=right message=move width=(right ? 300 : 200) height=40
"#,
    )?;
    fs::write(
        app.path().join("modules/apple/Motion.swift"),
        include_str!("UpdateAnimation.swift"),
    )?;
    super::run_native_panel(&source, "animation")
}

#[test]
#[ignore = "taps the system's contact picker on an owned simulator"]
fn a_person_chooses_contacts_in_the_system_picker() -> exact_apple_tool::Result<()> {
    super::check_native_fixture(
        "invite",
        "../../../modules/packages/contacts/tests/invite/app.contract",
        "testChoose",
        include_str!("../../../../modules/packages/contacts/tests/Choose.swift"),
    )
}

#[test]
#[ignore = "swipes the system's photo picker away on an owned simulator"]
fn a_photo_picker_that_is_swiped_away_can_open_again() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{run, strings};
    let fixture = repo_root().join("android/hybrid/tests/fixtures/supabase");
    let app = tempfile::tempdir()?;
    fs::copy(fixture.join("app.json"), app.path().join("app.json"))?;
    fs::create_dir(app.path().join("modules"))?;
    let module = "modules/supabase";
    let folders =
        [fixture.as_path(), app.path()].map(|root| root.join(module).display().to_string());
    run("cp", &strings(&["-R", &folders[0], &folders[1]]))?;
    let source = app.path().join("app.contract");
    fs::write(
        &source,
        r#"use choosePhoto from "local/supabase"

component App:
  state closed = 0
  mutation chosen as shape string then picked
  action choose:
    send chosen = choosePhoto()
  action picked:
    closed = chosen == some("") ? closed + 1 : closed
  view:
    column padding=80 gap=20:
      button "Choose" press=choose disabled=pending(chosen)
      text `Closed ${closed}`
"#,
    )?;
    super::check_native_fixture(
        "photo-picker",
        source.to_str().unwrap(),
        "testSwipe",
        include_str!("PhotoPicker.swift"),
    )
}

#[test]
fn pencil_interaction_requires_the_ios_provider() {
    let app = repo_root().join("modules/packages/pencil/tests/ink");
    contract::preflight(&app, Some("ios")).unwrap();
    for host in ["android", "macos", "web", "linux", "windows", "tvos"] {
        let errors = contract::preflight(&app, Some(host)).unwrap_err();
        assert!(
            errors
                .iter()
                .any(|error| error.remedy.contains("pencil-interaction")
                    && error.remedy.contains("tool buttons")),
            "{host}: {errors:?}"
        );
    }
}

fn pencil_plan(app: &Path) -> exact_plan::Plan {
    let source = app.join("app.contract");
    let built = contract::compile_path_for_build(&source, Default::default(), Some("ios")).unwrap();
    built.compiled.0.unwrap().0
}

#[test]
fn pencil_interaction_links_only_when_placed_on_ios() {
    use exact_apple_tool::build::native_views::local;

    let app = repo_root().join("modules/packages/pencil/tests/ink");
    let mut placed = pencil_plan(&app);
    let packages = local::ios(&placed, &app).unwrap();
    assert!(packages.selected() && packages.views && !packages.calls);

    let plain = contract::compile("component App:\n  view:\n    text \"Ink\"\n").unwrap();
    let unlisted = tempfile::tempdir().unwrap();
    for dir in [unlisted.path(), app.as_path()] {
        let packages = local::ios(&plain, dir).unwrap();
        assert!(!packages.selected() && !packages.views);
    }

    let refusal = local::macos(&placed, &app)
        .err()
        .expect("macOS linked the Pencil provider");
    assert!(refusal.contains("pencil-interaction"), "{refusal}");

    let extension = placed.views[0].extension;
    placed.strings.set(
        extension.0 as usize,
        format!("schema:core:{}", "0".repeat(64)),
    );
    let refusal = local::ios(&placed, &app)
        .err()
        .expect("iOS linked a stale Pencil schema");
    assert!(
        refusal.contains("Recompile") && refusal.contains("/pencil"),
        "{refusal}"
    );
}

#[test]
#[ignore = "runs the generated Pencil provider on an iPad simulator"]
fn pencil_interaction_delivers_typed_gestures() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{build::native_views::local, run, run_swift, strings};
    let package = repo_root().join("modules/packages/pencil");
    let app = package.join("tests/ink");
    let plan = pencil_plan(&app);
    let temp = tempfile::tempdir()?;
    let out = temp.path();
    let sdk = run(
        "xcrun",
        &strings(&["--sdk", "iphonesimulator", "--show-sdk-path"]),
    )?;
    let triple = "arm64-apple-ios17.0-simulator";
    local::ios(&plan, &app)?.attach(
        &local::Build {
            out,
            cache: out,
            resources: out,
            sdk: &sdk,
            sdk_name: "iphonesimulator",
            triple,
            has_exact_modules: false,
        },
        &mut vec![],
    )?;
    let probe = out.join("probe");
    let mut args = strings(&[
        "--sdk",
        "iphonesimulator",
        "swiftc",
        "-parse-as-library",
        "-swift-version",
        "6",
        "-target",
        triple,
        "-lExactAppModules",
        "-lExactModules",
    ]);
    args.extend([
        "-I".into(),
        out.display().to_string(),
        "-L".into(),
        out.display().to_string(),
        out.join("ExactPencilBindings.swift").display().to_string(),
        package.join("swift/Pencil.swift").display().to_string(),
        package.join("tests/Gestures.swift").display().to_string(),
        "-o".into(),
        probe.display().to_string(),
    ]);
    run_swift(&args, out)?;
    let mut device = Simulator::pad(&format!("pencil-{}", std::process::id()))?;
    let result = device.run_probe(&probe);
    device.delete()?;
    let output = result?;
    assert!(
        output.status.success() && output.stdout.starts_with(b"passed"),
        "{output:?}"
    );
    Ok(())
}

#[test]
fn goal_gauge_requires_an_import() {
    use exact_apple_tool::build::native_views::local;
    let app = repo_root().join("apple/tool/tests/native_views/gauge");
    let source = app.join("app.contract");
    let plain = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    for host in ["ios", "macos"] {
        let built =
            contract::compile_path_for_build(&source, Default::default(), Some(host)).unwrap();
        let gauge = built.compiled.0.unwrap().0;
        let packages = if host == "ios" {
            local::ios
        } else {
            local::macos
        };
        assert!(packages(&gauge, &app).unwrap().selected());
        assert!(!packages(&plain, &app).unwrap().selected());
    }
}

#[test]
#[ignore = "reads a circular goal in an owned iOS simulator"]
fn goal_gauge() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "goal-gauge",
        "native_views/gauge/app.contract",
        "testGoalGauge",
        include_str!("Goal.swift"),
    )
}

fn reading_editor_app() -> exact_apple_tool::Result<tempfile::TempDir> {
    let app = tempfile::tempdir()?;
    for (name, source) in exact_module_schema::local::install::files("reading-editor")? {
        let file = app.path().join("modules/reading-editor").join(name);
        fs::create_dir_all(file.parent().unwrap())?;
        fs::write(file, source)?;
    }
    fs::write(
        app.path().join("app.json"),
        r#"{"app":{"id":"org.example.widgets","name":"Widgets"},"packages":["local/reading-editor"]}"#,
    )?;
    Ok(app)
}

#[test]
fn readings_follow_the_original_replacement_range() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{run, strings};

    let temp = reading_editor_app()?;
    let app = temp.path();
    let schema = exact_module_schema::local::interface(app, "local/reading-editor").unwrap();
    let generated =
        exact_module_schema::codegen::generate_swift6_package(&schema, &["core"], "Foundation")
            .unwrap();
    let types = app.join("Types.swift");
    fs::write(&types, &generated[0].content)?;
    let bin = app.join("check");
    run(
        "xcrun",
        &strings(&[
            "swiftc",
            "-parse-as-library",
            types.to_str().unwrap(),
            app.join("modules/reading-editor/apple/ReadingDocument.swift")
                .to_str()
                .unwrap(),
            "apple/tool/tests/native_views/DocumentEdits.swift",
            "-o",
            bin.to_str().unwrap(),
        ]),
    )?;
    run(bin.to_str().unwrap(), &[])?;
    Ok(())
}

#[test]
#[ignore = "edits attributed text through a UIKit input method on Simulator"]
fn reading_editor_preserves_annotations() -> exact_apple_tool::Result<()> {
    use exact_apple_tool::{run_swift_in, strings};

    let fixture = repo_root().join("apple/tool/tests/native_views");
    let app = reading_editor_app()?;
    let entry = app.path().join("app.contract");
    fs::copy(
        repo_root().join("modules/schema/src/local/install/reading-editor/readings.contract"),
        &entry,
    )?;
    let product = exact_apple_tool::build::build_simulator_app("reading-editor", &entry)?;
    let out = product.bundle.parent().unwrap();
    let probe = out.join("edits");
    let args = strings(&[
        "--sdk",
        "iphonesimulator",
        "swiftc",
        "-swift-version",
        "6",
        "-parse-as-library",
        "-target",
        "arm64-apple-ios17.0-simulator",
        "-I",
        ".",
        "-L",
        ".",
        "-lLocalReadingEditor",
        "-lExactAppModules",
        "-lExactModules",
        fixture.join("ReadingEdits.swift").to_str().unwrap(),
        "-o",
        probe.to_str().unwrap(),
    ]);
    run_swift_in(out, &args, out)?;
    let mut device = Simulator::named("reading-editor")?;
    let output = device.run_probe(&probe)?;
    assert!(
        output.status.success() && output.stdout.starts_with(b"passed"),
        "{output:?}"
    );
    device.install(&product)?;
    let source =
        include_str!("ReadingForm.swift").replace("PRODUCT_IDENTIFIER", &product.identifier);
    xctest::run_xctest(&device, "testReadingForm", &source)?;
    device.delete()
}

#[test]
#[ignore = "swipes away a nested UIKit sheet and looks up a second word"]
fn dictionary_is_a_child_of_each_sheet() -> exact_apple_tool::Result<()> {
    let temp = tempfile::tempdir()?;
    let app = temp.path();
    let module = app.join("modules/lookup");
    fs::create_dir_all(module.join("ios"))?;
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.lookup","name":"Words"},"packages":["local/lookup"]}"#,
    )?;
    fs::write(
        module.join("module.contract"),
        "module:\n  view word-lookup:\n    prop term: string\n",
    )?;
    fs::write(
        module.join("ios/Lookup.swift"),
        include_str!("../navigation/Lookup.swift"),
    )?;
    let nested = include_str!("../navigation/nested-sheet.contract")
        .replace("  action options:", "  state term = \"\"\n  action options:\n    term = term == \"book\" ? \"tree\" : \"book\"")
        .replace("button press=", "button margin-top=60 press=");
    let entry = app.join("app.contract");
    fs::write(
        &entry,
        format!("use word-lookup from \"local/lookup\"\n{nested}\n            word-lookup term=term width=\"100%\" flex=1\n"),
    )?;
    let product = exact_apple_tool::build::build_simulator_app("lookup-sheet", &entry)?;
    let test = include_str!("../navigation/LookupSheet.swift")
        .replace("PRODUCT_IDENTIFIER", &product.identifier);
    let mut device = Simulator::named_for_automation("lookup-sheet")?;
    device.install(&product)?;
    let result = xctest::run_xctest(&device, "testLookupSheet", &test);
    let log = fs::read_to_string(device.documents(&product)?.join("lookup"));
    eprintln!("Lookup callbacks {log:?}");
    device.delete()?;
    result?;
    let cycle = "adding\nappeared\nadded\nswipe\ndisappeared\nremoving\nremoved\ndestroy\n";
    assert_eq!(log?, format!("book\n{cycle}tree\n{cycle}"));
    Ok(())
}

#[test]
#[ignore = "presses Contract buttons in a SwiftUI card on an owned simulator"]
fn native_slot_card() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "d2-native-children",
        "native_views/slots/app.contract",
        "testSlotCard",
        include_str!("SlotCard.swift"),
    )
}

#[test]
#[ignore = "follows a link and swipes back on an iOS simulator"]
fn hosted_page_takes_back_while_it_has_history() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "hosted-back",
        "native_views/hosted/app.contract",
        "testPageBack",
        include_str!("hosted/Observe.swift"),
    )
}

#[test]
#[ignore = "reads the insets of a module's table under a bottom bar on an iOS simulator"]
fn a_bottom_bar_reserves_in_a_modules_table() -> exact_apple_tool::Result<()> {
    check_native_fixture(
        "bar-space",
        "native_views/bar/app.contract",
        "testBarSpace",
        include_str!("bar/Observe.swift"),
    )
}
