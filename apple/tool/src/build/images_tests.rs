use super::*;
#[test]
fn seeded_image_api_hooks_refuse_missing_and_duplicate_declarations() {
    let source = SESSION_HEADER;
    image_api_from(source, true, true, false, false, false).unwrap();
    let anchor = "void *exact_snapshot_create(void);";
    assert_eq!(source.matches(anchor).count(), 1);
    for seed in [
        source.replace(anchor, ""),
        source.replace(anchor, &anchor.repeat(2)),
    ] {
        assert!(image_api_from(&seed, true, true, false, false, false)
            .unwrap_err()
            .to_string()
            .contains("restore exactly one"));
    }
}

#[test]
fn image_snapshot_exports_follow_scene_admission() {
    for (admission, panels) in [(false, false), (false, true), (true, false), (true, true)] {
        let (header, swift) =
            image_api_from(SESSION_HEADER, admission, panels, false, !panels, panels).unwrap();
        assert!(!header.contains("presenter_title"));
        assert!(!swift.contains("presenter_title"));
        let backdrop = "exact_images_snapshot_backdrop_colour";
        assert_eq!(header.contains(backdrop), !panels);
        assert_eq!(swift.contains(backdrop), !panels);
        for symbol in [
            "exact_images_revision_platform_paint",
            "exact_images_snapshot_platform_paint",
            "exact_images_snapshot_detail_platform_paint",
        ] {
            assert_eq!(header.contains(symbol), panels);
            assert_eq!(swift.contains(symbol), panels);
        }
        for suffix in ["dialog_can_open", "modal_dialog", "set_modal_panel"] {
            let name = format!("exact_images_snapshot_{suffix}");
            assert_eq!(header.contains(&name), panels, "{name}");
            assert_eq!(swift.contains(&name), panels, "{name}");
        }
        for suffix in ["visit_titles", "title", "apply_measured"] {
            let name = format!("exact_images_snapshot_{suffix}");
            assert_eq!(header.contains(&name), admission);
            assert_eq!(swift.contains(&name), admission);
        }
        assert!(header.contains(
            "void exact_images_snapshot_visit_reorders(const void *, void *, ExactReorderRowEmit);"
        ));
        assert!(swift.contains("exact_images_snapshot_visit_reorders"));
    }
}

#[cfg(target_os = "macos")]
#[test]
fn image_snapshot_visitors_are_c_callbacks() {
    let dir = tempfile::tempdir().unwrap();
    let (scene, _) = scene_headers::scene_headers(true, false, true, true, true, false);
    let (mut header, mut swift) =
        image_api_from(SESSION_HEADER, true, false, true, true, true).unwrap();
    scroll_clip::emit(true, &mut header, &mut swift);
    fs::write(dir.path().join("Scene.h"), scene).unwrap();
    fs::write(
        dir.path().join("Bridge.h"),
        format!("{SESSION_HEADER}\n{header}{GESTURE_BRIDGE_C_HEADER}"),
    )
    .unwrap();
    let callbacks = "
import CoreGraphics
struct Snapshot { let raw: UnsafeRawPointer }
let readMargin: (UnsafeRawPointer?, UInt32) -> UnsafePointer<ExactScrollClip>? = exact_images_snapshot_scroll_clip
let reorder: ExactReorderVisit = exact_snapshot_visit_reorders
let titles: @convention(c) (
  UnsafeRawPointer?, UnsafeMutableRawPointer?, ExactVisitTitleEmit?
) -> Void = exact_snapshot_visit_titles
";
    fs::write(dir.path().join("Links.swift"), swift + callbacks).unwrap();
    let args = strings(&[
        "swiftc",
        "-typecheck",
        "-parse-as-library",
        "-Xcc",
        "-DSCENE_ADMISSION",
        "-import-objc-header",
        "Bridge.h",
        "Links.swift",
    ]);
    crate::run_in(dir.path(), "xcrun", &args).unwrap();
}

#[test]
fn stamp_templates_link_empty_vectors_image_events_and_taps_inside_buttons() {
    use core_product::{Own, Selected};
    let plan = contract::compile(include_str!("../../../development/app.contract")).unwrap();
    for (action, resident, shared) in [
        (BuildAction::LinkOwn(Own::DynamicCore), false, true),
        (BuildAction::Compile, true, true),
        (BuildAction::LinkOwn(Own::Core), false, false),
        (
            BuildAction::ModuleHost(Path::new("kit"), false),
            false,
            true,
        ),
    ] {
        let host = Selected::of(&action);
        let (images, hit, events) = host.image_readers(&plan, resident, None);
        assert_eq!(
            host.vector_data(&plan, resident, false).unwrap(),
            shared.then(|| vec![0; 4])
        );
        assert_eq!([images, hit, events.load, events.error], [shared; 4]);
    }
}

#[test]
fn image_results_link_only_the_selected_callbacks() {
    for (binding, load, error) in [
        ("", false, false),
        ("load=done", true, false),
        ("error=failed", false, true),
        ("load=done error=failed", true, true),
    ] {
        let source = format!(
            r#"component App:
  state status = ""
  action done:
    status = "loaded"
  action failed(message: string):
    status = message
  view:
    column:
      image "symbol:star" {binding}
      text status
"#
        );
        let plan = contract::compile(&source).unwrap();
        let hooks = ImageEvents::select(&plan, true, false);
        let mut out = String::new();
        hooks.emit(&mut out);
        assert_eq!(out.contains("func notifyImageLoadedHook("), load);
        assert_eq!(out.contains("func notifyImageFailedHook("), error);
        assert_eq!(out.contains("ImageLoadHost"), load || error);
        assert!(!ImageEvents::select(&plan, false, true).any());
        assert!(ImageEvents::select(&plan, true, true).error);
        if error {
            assert!(
                CapturedInputs::for_plan(&plan, false, false, false, false)
                    .unwrap()
                    .shown
            );
        }
    }
}

#[test]
fn only_a_fixed_core_product_can_separate_image_events() {
    use core_product::{Own, Selected};

    let action = BuildAction::LinkOwn(Own::Core);
    let mut fixed = Selected::of(&action);
    assert!(fixed.separate_image_events(false));
    assert!(!fixed.separate_image_events(true));
    assert!(!Selected::for_build(&action, true).separate_image_events(false));
    fixed.config.uikit.delivery_check = true;
    assert!(!fixed.separate_image_events(false));
    assert!(!Selected::of(&BuildAction::LinkOwn(Own::DynamicCore)).separate_image_events(false));
}

#[test]
fn only_a_load_action_with_a_parameter_links_the_source_size() {
    use core_product::{Own, Selected};

    for (parameter, reads) in [("", false), ("(e: ImageLoadEvent)", true)] {
        let source = format!(
            r#"component App:
  state ready = false
  action done{parameter}:
    ready = true
  view:
    image "assets/photo.jpg" load=done
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut host = Selected::of(&BuildAction::LinkOwn(Own::Core));
        host.configure_plan_providers(&plan, &serde_json::json!({}), (false, false, false))
            .unwrap();
        let mut archive = CoreArchivePlan {
            images: true,
            target: "aarch64-apple-ios".into(),
            catalogue: "rust-native-images".into(),
            piece: "shown".into(),
            ..host.config
        };
        let mut hooks = swift_hooks::SwiftHooks::default();
        hooks.image_events = ImageEvents::select(&plan, true, false);
        let mut swift = String::new();
        hooks
            .link_images(&archive, false, false, &mut String::new(), &mut swift)
            .unwrap();
        assert_eq!(
            archive.product_rustflags().contains(&"exact_load_sizes"),
            reads
        );
        assert_eq!(swift.contains("let size: CGSize?"), reads);
        archive.select_controls(&hooks);
        assert!(!archive.product_rustflags().contains(&"exact_image_events"));
        archive.catalogue = "rust-typography-images".into();
        let flags = archive.product_rustflags();
        assert!(flags.contains(&"exact_image_events"));
        assert!(!flags.contains(&"exact_native"));
        assert_eq!(flags.contains(&"exact_load_sizes"), reads);
        hooks.image_events = ImageEvents::default();
        archive.select_controls(&hooks);
        assert!(!archive.product_rustflags().contains(&"exact_image_events"));
    }
}

#[test]
fn cache_reader_follows_the_loading_choice() {
    let plan = contract::compile(include_str!("../../tests/images/offline.contract")).unwrap();
    let mut hooks = swift_hooks::SwiftHooks::default();
    hooks.select_image_readers(&plan, false);
    assert!(!hooks.image_cache_only);
    hooks.images = true;
    hooks.select_image_readers(&plan, false);
    assert!(hooks.image_cache_only);
    hooks.row_raster = true;
    let mut links = String::new();
    hooks.emit(&mut links);
    assert!(links.contains("func rowRasterNeedsImageView("));
}

#[test]
fn image_data_decoder_follows_the_image_source() {
    use crate::build::swift_hooks::SwiftHooks;
    for (expression, selected) in [
        (r#""assets/card.png""#, false),
        (r#""https://cdn.example/photo""#, false),
        (r#""symbol:star""#, false),
        (r#""data:image/png,raw""#, false),
        (r#""data:image/svg+xml;base64,AA==""#, false),
        (r#""data:image/png;base64,AA==""#, true),
        (r#"" DATA:IMAGE/GIF;BASE64,AA== ""#, true),
        ("body", true),
        (r#"body == "" ? "assets/photo.jpg" : body"#, true),
        (r#"`https://cdn.example/${body}`"#, false),
        (r#"`assets/${body}.png`"#, false),
        (r#"`da${body}`"#, true),
        (r#"`data:${body}`"#, true),
        (r#"`data:image/webp;base64,${body}`"#, true),
        (
            r#"body == "" ? "assets/photo.jpg" : "data:image/jpeg;base64,AA==""#,
            true,
        ),
    ] {
        let source = format!(
            r#"component App:
  state body = ""
  action edit(v: string):
    body = v
  view:
    column:
      input value=body input=edit aria-label="Image URL"
      image ({expression})
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut links = String::new();
        let mut hooks = SwiftHooks {
            images: true,
            ..Default::default()
        };
        hooks.select_image_readers(&plan, false);
        assert!(!hooks.image_cache_only);
        hooks.emit(&mut links);
        assert_eq!(
            links.contains("Data(base64Encoded:"),
            selected,
            "{expression}"
        );
    }
}

#[test]
fn remote_tab_icons_follow_the_plan_and_reloadable_hosts() {
    use crate::build::swift_link::select_opt_in_hosts;
    let local = include_str!("../../tests/test_identifiers/app.contract");
    let remote = local.replace("symbol:layers", "https://example.org/profile.png");
    let root = root().join("apps/hello");
    let select = |source: &str, canvas, resident, origin| {
        let plan = contract::compile(source).unwrap();
        let mut own = core_product::Selected::of(&BuildAction::Link);
        own.configure_plan_providers(&plan, &serde_json::json!({}), (canvas, resident, origin))
            .unwrap();
        let mut files = Vec::new();
        let hosts =
            select_opt_in_hosts(&plan, &root, canvas, resident, false, &mut files, &own).unwrap();
        assert_eq!(
            files.iter().any(|f| f.ends_with("TabPhotos.swift")),
            hosts.remote_tab_icons
        );
        if !resident {
            let archive = core_product::CoreArchivePlan {
                target: "aarch64-apple-ios".into(),
                catalogue: "rust-native-images".into(),
                piece: "session".into(),
                images: true,
                ..own.config.clone()
            };
            let args = core_product::core_archive_recipe(".", &archive, Some("links.rs")).unwrap();
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_tab_images")),
                hosts.remote_tab_icons
            );
            if hosts.remote_tab_icons {
                assert!(own.is_core());
            }
        }
        (hosts.native_tab_bar, hosts.remote_tab_icons)
    };
    assert_eq!(select(local, false, false, false), (true, false));
    let mixed = local.replace("tablist", "Tablist");
    assert_eq!(select(&mixed, false, false, false), (false, false));
    assert_eq!(select(&remote, false, false, false), (true, true));
    assert_eq!(select(local, false, true, false), (true, true));
    assert_eq!(select(&remote, true, false, false), (false, false));
    assert_eq!(select(&remote, false, false, true), (false, false));
    assert_eq!(select(local, false, false, true), (true, false));
    for (start, remote) in [("assets/tabs/", false), ("", true), ("https://", true)] {
        let icon = format!("`{start}${{value}}.png`");
        let source = local.replace("\"symbol:layers\"", &icon);
        let linked = select(&source, false, false, false);
        assert_eq!(linked, (true, remote), "{icon}");
    }
    let shared = r#"routes nav:
  tab home "/"
  tab saved "/saved"
component App:
  state path = ""
  action edit(next: string):
    path = next
  action pick(name: string):
    nav = select(nav, name)
  view:
    column:
      input value=path input=edit aria-label="Icon" placeholder="Path"
      Wrapper(icon="assets/a.png", pick=pick)
      Wrapper(icon="assets/b.png", pick=pick)
component Wrapper(icon: string, pick: action(string)):
  view:
    column:
      Inner(icon=icon, pick=pick)
      Inner(icon="assets/other.png", pick=pick)
component Inner(icon: string, pick: action(string)):
  view:
    Bar(icon=icon, pick=pick)
component Bar(icon: string, pick: action(string)):
  view:
    row role="tablist":
      button role="tab" press=pick("home"):
        image (icon) alt=""
        text "Home"
      button role="tab" press=pick("saved"):
        image "symbol:star" alt=""
        text "Saved"
"#;
    assert_eq!(select(shared, false, false, false), (true, false));
    for arg in ["path", r#""https://example.org/me.png""#] {
        let third = format!("      Wrapper(icon={arg}, pick=pick)\ncomponent Wrapper");
        let source = shared.replace("component Wrapper", &third);
        assert_eq!(select(&source, false, false, false), (true, true));
    }
}

#[test]
fn symbol_effects_and_values_link_only_for_images_that_request_them() {
    for effect in [
        "",
        " -exact-symbol-value=0",
        r#" -exact-symbol-effect="none""#,
        r#" -exact-symbol-effect="replace""#,
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    image \"symbol:play-fill\"{effect}\n"
        ))
        .unwrap();
        for (reloadable, button) in [(false, false), (false, true), (true, true)] {
            let mut hooks = swift_hooks::SwiftHooks {
                images: true,
                button,
                ..Default::default()
            };
            hooks.select_image_readers(&plan, reloadable);
            let mut links = String::new();
            hooks.emit(&mut links);
            assert_eq!(
                links.contains("variableValue:"),
                reloadable || effect.contains("symbol-value")
            );
            assert_eq!(
                links.contains("setSymbolImage("),
                reloadable || effect.contains("replace")
            );
            assert_eq!(
                links.contains("func buttonReplacement("),
                button && reloadable
            );
        }
    }
}

#[test]
fn button_symbols_follow_the_mount_even_when_the_image_is_conditional() {
    for (indent, nested) in [("      ", false), ("        ", true)] {
        let plan = contract::compile(&format!(
            r#"component App:
  state shown = true
  view:
    column:
      button:
        text "Play"
{indent}if shown:
{indent}  image "symbol:play-fill" -exact-symbol-effect="replace"
"#
        ))
        .unwrap();
        for reloadable in [false, true] {
            let mut hooks = swift_hooks::SwiftHooks {
                images: true,
                button: true,
                ..Default::default()
            };
            hooks.select_image_readers(&plan, reloadable);
            let mut links = String::new();
            hooks.emit(&mut links);
            for reader in [
                "func buttonSymbolUpdate(",
                "symbolUpdate: buttonSymbolUpdate",
                "func buttonReplacement(",
                "func queueButtonFaceSizeHook(",
            ] {
                assert_eq!(links.contains(reader), nested || reloadable, "{reader}");
            }
        }
    }
}

#[test]
fn only_images_with_a_stand_in_or_a_fade_link_the_reader() {
    use core_product::{Own, Selected};
    for attr in ["", "fadeDuration=250", "placeholder=\"assets/small.png\""] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    image \"https://example.com/a.png\" alt=\"\" {attr}\n"
        ))
        .unwrap();
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.configure_plan_providers(&plan, &serde_json::json!({}), (false, false, false))
            .unwrap();
        own.config.target = "aarch64-apple-ios".into();
        own.config.catalogue = "rust-native".into();
        own.config.piece = "session".into();
        let args = core_archive_recipe("out", &own.config, Some("links.rs")).unwrap();
        let mut hooks = swift_hooks::SwiftHooks {
            images: true,
            row_recycle: true,
            row_raster: true,
            ..Default::default()
        };
        hooks.select_image_readers(&plan, false);
        let (mut header, mut swift) = (String::new(), String::new());
        hooks
            .link_images(&own.config, false, false, &mut header, &mut swift)
            .unwrap();
        hooks.emit(&mut swift);
        let enabled = !attr.is_empty();
        assert_eq!(args.iter().any(|a| a.contains("exact_image_fade")), enabled);
        assert_eq!(header.contains("exact_snapshot_image_stand_in"), enabled);
        assert_eq!(swift.contains("class ImageArrival"), enabled);
        assert_eq!(swift.contains("func rowRasterNeedsImageView("), enabled);
    }
}

#[test]
fn picture_cache_follows_only_the_selected_host_and_its_account() {
    let app = r#"source thumb(token: string) -> Image:
  url "https://photos.example/thumb"
  header "Authorization" "Bearer {token}"

component App:
  state user = "one"
  resource photo = thumb("key")
  view:
    text photo.src
"#;
    let plan = contract::compile(app).unwrap();
    let mut manifest = serde_json::json!({
        "app": {"id": "org.example.photos"},
        "host": {"ios": {"pictureCache": {"sources": ["thumb"], "account": "user"}}}
    });
    for (host, enabled) in [("ios", true), ("macos", false)] {
        let cache = PictureCache::read(&manifest, host).unwrap();
        assert_eq!(cache.is_some(), enabled);
        let (mut header, mut swift) = (String::new(), String::new());
        link_source_pictures(
            &mut header,
            &mut swift,
            !enabled,
            true,
            false,
            cache.as_ref(),
        );
        assert_eq!(header.contains("exact_request_picture_source"), enabled);
        assert_eq!(swift.contains("keptSourcePictures()"), enabled);
        if let Some(cache) = cache {
            cache.check(&plan, false).unwrap();
            assert!(cache.check(&plan, true).unwrap_err().contains("account"));
            let leaked = contract::compile(&app.replace("/thumb", "/thumb/{token}")).unwrap();
            assert!(cache
                .check(&leaked, false)
                .unwrap_err()
                .contains("Authorization"));
        }
    }
    manifest["host"]["ios"]["pictureCache"] = serde_json::json!({"sources":["thumb"]});
    manifest["auth"] = serde_json::json!({"secret":"auth.access_token"});
    let cache = PictureCache::read(&manifest, "ios").unwrap().unwrap();
    assert!(cache.check(&plan, false).unwrap_err().contains("account"));
    assert!(cache
        .check(&plan, true)
        .unwrap_err()
        .contains("auth.access_token"));
    let signed = contract::compile(&app.replace("{token}", "{secret:auth.access_token}")).unwrap();
    cache.check(&signed, true).unwrap();
}

#[test]
fn local_origin_refuses_picture_cache_by_name_before_checking_sources() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("app.contract");
    fs::write(
        dir.path().join("app.json"),
        r#"{"app":{"id":"org.example.notes","name":"Notes"},
            "host":{"ios":{"pictureCache":{"account":"user","sources":["thumb"]}}}}"#,
    )
    .unwrap();
    fs::write(
        &source,
        r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component App:
  state user = "one"
  view:
    list virtualized=true height=384 estimated-item-height=48:
      for n in notes:
        row height=48:
          text n.id
"#,
    )
    .unwrap();
    let compiled = contract::compile_path_collection_mapped(&source).unwrap();
    let expected = "Remove host.ios.pictureCache from this collection. It needs an account partition or an app without a collection.";
    let errors =
        crate::admit::check_ios_product(compiled.plan.plan(), dir.path(), true, false, true, true)
            .unwrap_err();
    assert!(errors.iter().any(|e| e.message == expected), "{errors:?}");
    let error = origin::admit_ios_collection(&source, compiled)
        .err()
        .unwrap();
    assert!(error.to_string().contains(expected), "{error}");
}

#[test]
fn embedded_button_symbols_survive_a_sibling_image() {
    let plan = contract::compile(
        r#"component App:
  view:
    column:
      button "Play"
      image "symbol:play-fill" -exact-symbol-effect="replace""#,
    )
    .unwrap();
    let swift = crate::build::native_session::Host::default()
        .appearance()
        .images()
        .button()
        .heading()
        .native_hints()
        .emit(&plan)
        .unwrap()
        .swift;
    for hook in [
        "symbolUpdate: buttonSymbolUpdate",
        "func buttonSymbolIdentityHook(",
        "func queueButtonFaceSizeHook(",
        "func buttonReplacement(",
    ] {
        assert!(swift.contains(hook), "{hook}");
    }
}

#[test]
fn a_windows_path_names_the_picture_of_the_plan() {
    let plan =
        contract::compile("component App:\n  view:\n    image \"assets/tabs/home.png\"\n").unwrap();
    let name = asset_name(r"assets\tabs\home.png", '\\');
    let unread = || Err::<Vec<u8>, _>("a literal needs no format check");
    assert_eq!(page_pictures(&plan).selects(&name, unread), Ok(true));
}
