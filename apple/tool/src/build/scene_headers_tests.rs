use super::scene_headers;
use crate::build::{
    core_archive_recipe,
    core_product::{Own, Selected},
    swift_hooks::SwiftHooks,
    BuildAction,
};

#[test]
fn session_bridge_compiles_for_vectors_with_and_without_image_records() {
    let dir = tempfile::tempdir().unwrap();
    for (images, area, backdrop, limits, rect) in [
        (false, "", false, false, false),
        (true, r#"position-area="right""#, false, true, false),
        (false, r#"position-anchor="--word""#, true, true, false),
        (false, "", true, false, false),
        (true, "", false, false, true),
    ] {
        let action = if rect {
            r#"  action define(x: number):
    showPopover("definition", source="page", sourceRect=DOMRect(x=x, y=32, width=64, height=18))
"#
        } else {
            ""
        };
        let rows = if backdrop {
            "        ::backdrop:\n          backdrop-filter=\"blur(8px)\"\n"
        } else {
            ""
        };
        let plan = contract::compile(&format!(
            r#"component App:
{action}  view:
    column:
      button "Word" id="page" anchor-name="--word" popovertarget="definition"
      column id="definition" popover="auto" {area}:
        text "Definition"
      dialog aria-label="Edit":
{rows}        text "exact-backdrop-color"
"#
        ))
        .unwrap();
        let side = !area.is_empty() || rect;
        let named = area.contains("position-anchor");
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.configure_plan_providers(&plan, &serde_json::json!({}), (false, false, false))
            .unwrap();
        own.links = Some("links.rs".into());
        own.config.uikit.sheet_stops = limits;
        own.config.target = "aarch64-apple-ios".into();
        own.config.catalogue = "rust-native".into();
        own.config.piece = "session".into();
        let args = crate::build::core_archive_recipe("out", &own.config, Some("links.rs")).unwrap();
        for (flag, selected) in [
            ("exact_sheet_stops", limits),
            ("exact_apple_backdrop", backdrop),
            ("exact_popover_side", side),
            ("exact_popover_anchor", named),
            ("exact_popover_rect", rect),
        ] {
            assert_eq!(
                args.iter().any(|arg| arg.contains(flag)),
                selected,
                "{flag}"
            );
        }
        let mut sources = Vec::new();
        let mut hooks = crate::build::swift_link::select_opt_in_hosts(
            &plan,
            dir.path(),
            false,
            false,
            false,
            &mut sources,
            &own,
        )
        .unwrap();
        hooks.alerts = crate::selection::alerts(&plan);
        // Swift chains the transport header before the host's bridging header.
        let mut bridge = String::from("#include \"Carrier.h\"\n");
        own.select_scene_fields(&mut bridge);
        hooks.link_dialog_fields(&mut bridge, &mut sources);
        for (file, selected) in [
            ("PopoverSide.swift", side),
            ("PopoverAnchor.swift", named),
            ("PopoverRect.swift", rect),
        ] {
            assert_eq!(
                sources.iter().any(|p| p.ends_with(file)),
                selected,
                "{file}"
            );
        }
        let mut registry = String::new();
        hooks.emit(&mut registry);
        assert_eq!(
            registry.contains("UIBlurEffect(style: .systemUltraThinMaterial)"),
            backdrop
        );
        let bytes = 32 + 4 * u32::from(side) + 12 * u32::from(backdrop);
        let (h, _) = scene_headers(false, true, true, true, images, false);
        std::fs::write(dir.path().join("Scene.h"), h).unwrap();
        let source = dir.path().join("bridge.c");
        bridge += "#include \"Session.h\"\n#ifdef IMAGES\nvoid check(void) { (void)&exact_images_sizes; }\n#endif\n";
        bridge +=
            &format!("_Static_assert(sizeof(ExactSceneDialog) == {bytes}, \"Dialog layout\");\n");
        let chrome = if limits { 64 } else { 60 };
        bridge +=
            &format!("_Static_assert(sizeof(ExactSceneChrome) == {chrome}, \"Chrome layout\");\n");
        std::fs::write(&source, bridge).unwrap();
        let mut cc = std::process::Command::new("cc");
        cc.args([
            "-fsyntax-only",
            "-DVECTORS",
            "-I../include",
            "-I../transport",
            "-I",
        ])
        .arg(dir.path());
        if images {
            cc.arg("-DIMAGES");
        }
        let out = cc.arg(&source).output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

/// The archive lends the host its dialog rows. With a different size on each side, the host reads
/// each row after the first from the wrong place.
#[test]
fn the_archive_and_the_host_agree_on_the_dialog_row_in_every_product() {
    use crate::build::{
        canvas::{Configuration, Host},
        catalogue, core_archive, delivery, native_session, origin, origin_product,
        prebuilt::{Recipe, ResidentKind},
        session_archive::SessionArchive,
        swift_link,
    };
    const CFG: &str = "exact_apple_backdrop";
    const DEVICE: &str = "aarch64-apple-ios";
    const COLOUR: &str = "exact_backdrop_colour";
    let flags = |args: &str| [args.contains(CFG), args.contains(COLOUR)];
    let dir = tempfile::tempdir().unwrap();
    let notes = crate::root().join("apps/notes/release");
    let source = notes.join("app.contract");
    let target = origin::Target::Standalone(&notes, false);
    let account = origin::compile_for_build(None, &source, target, false, |errors| {
        contract::format_compile_errors(&errors).into()
    });
    let account = account.unwrap().1.expect("an account app");
    let canvas = Host::Standalone {
        declares_activities: false,
        ibex_carrier: false,
        app_code: false,
        app_direct: false,
        app_http: false,
        app_upload: false,
        app_download: false,
        app_secrets: false,
    };
    for (rows, declared, colour) in [
        ("", false, false),
        (
            "      ::backdrop:\n        background-color=\"red\"\n",
            true, false,
        ),
        (
            "      ::backdrop:\n        background-color=\"-exact-platform-color(ios tintColor, #0006)\"\n",
            true, true,
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    dialog id=\"edit\" aria-label=\"Edit\":\n{rows}      text \"Draft\"\n"
        ))
        .unwrap();
        // The host's own choice, as the product builder makes it.
        let host = |action: BuildAction<'_>, product: (bool, bool, bool)| {
            let mut own = Selected::of(&action);
            own.configure_plan_providers(&plan, &serde_json::json!({}), product)
                .unwrap();
            own.config.target = DEVICE.into();
            own.config.catalogue = "rust-native".into();
            own.config.piece = "session".into();
            let (canvas, resident, _) = product;
            let dynamic = own.is_dynamic_core();
            let mut sources = Vec::new();
            let hooks = swift_link::select_opt_in_hosts(
                &plan,
                dir.path(),
                canvas,
                resident,
                dynamic,
                &mut sources,
                &own,
            )
            .unwrap();
            let mut bridge = String::new();
            hooks.link_dialog_fields(&mut bridge, &mut sources);
            (
                [bridge.contains("#define EXACT_APPLE_BACKDROP 1"), hooks.backdrop_colour],
                hooks,
                own,
            )
        };
        let ordinary = (false, false, false);
        let fixed = [declared, colour];
        let reloadable = [true, true];
        let mut products = Vec::new();

        let (swift, ..) = host(BuildAction::Link, ordinary);
        let archive = SessionArchive::for_plan(&plan, false, None).unwrap_or_default();
        let (.., args) = archive.recipe("out", DEVICE, "rust-native", "session");
        products.push(("session", swift, flags(&args.join(" ")), fixed));
        for (name, own) in [("core", Own::Core), ("tier 2", Own::Tier2)] {
            let (swift, mut hooks, own) = host(BuildAction::LinkOwn(own), ordinary);
            hooks.image_companion = true;
            let (mut header, mut registry) = (String::new(), String::new());
            hooks.link_images(&own.config, false, false, &mut header, &mut registry).unwrap();
            for source in [header, registry] {
                let exported = source.contains("exact_images_snapshot_backdrop_colour");
                assert_eq!(exported, colour, "{name}: {rows}");
            }
            let args = core_archive_recipe("out", &own.config, Some("links.rs")).unwrap();
            products.push((name, swift, flags(&args.join(" ")), fixed));
        }
        for (name, action) in [
            ("development host", BuildAction::LinkOwn(Own::DynamicCore)),
            ("module host", BuildAction::ModuleHost(dir.path(), false)),
        ] {
            let (swift, _, own) = host(action, ordinary);
            let pieces = ("rust-typography", "inputs");
            let args = core_archive::ios_dynamic_recipe("out", DEVICE, pieces, &own);
            products.push((name, swift, flags(&args.join(" ")), reloadable));
        }
        for (name, kind) in [
            ("resident", ResidentKind::Core),
            ("resident with calls", ResidentKind::Calls),
            ("resident canvas", ResidentKind::Canvas),
            ("resident canvas with calls", ResidentKind::CanvasCalls),
        ] {
            let (swift, ..) = host(BuildAction::Link, (kind.draws(), true, false));
            let rust = if kind.draws() {
                let host = Host::Resident(kind);
                Configuration::for_host(&plan, host).rust_flags(host, true)
            } else {
                Recipe::new(kind).rust_flags(true, None)
            };
            products.push((name, swift, flags(&rust), reloadable));
        }
        let (swift, ..) = host(BuildAction::Link, (true, false, false));
        let rust = Configuration::for_host(&plan, canvas).rust_flags(canvas, false);
        products.push(("canvas", swift, flags(&rust), fixed));

        let (swift, hooks, _) = host(BuildAction::Link, (false, false, true));
        let scene = if declared { "rust-native" } else { "rust" };
        let (_, args) = origin_product::command(
            dir.path(),
            (catalogue::target(true), false),
            (scene, "shown"),
            (false, account.archive, &hooks),
        )
        .unwrap();
        products.push(("collection", swift, flags(&args.join(" ")), fixed));
        let archive = origin_product::account_archive(scene, account.archive, &account, &hooks);
        let target = catalogue::target(true);
        let (_, args) =
            delivery::archive_command(target, "account-origin", Some(archive), false).unwrap();
        products.push(("account", swift, flags(&args.join(" ")), fixed));

        for product in products {
            let (name, swift, rust, expected) = product;
            assert_eq!((swift, rust), (expected, expected), "{name}: {rows}");
        }
        // The app builds its own session archive and declares what it holds.
        let app = || {
            native_session::Host::default()
                .alerts()
                .scene_content()
                .accessibility()
                .appearance()
                .native_hints()
        };
        assert_eq!(app().emit(&plan).is_err(), declared);
        for (host, holds) in [(app(), false), (app().apple_backdrop(), true)] {
            if !holds && declared {
                continue;
            }
            let bindings = host.emit(&plan).unwrap();
            let c = bindings
                .required_flags
                .contains(&"-DEXACT_APPLE_BACKDROP".to_owned());
            assert_eq!((c, bindings.required_cfgs.contains(&CFG)), (holds, holds));
            assert_eq!(bindings.swift.contains("func paintDialogBackdrop("), holds);
            for symbol in ["backdropClasses", "exact_snapshot_backdrop_colour", "followsTint"] {
                assert_eq!(bindings.swift.contains(symbol), colour, "{symbol}: {rows}");
            }
            assert_eq!(bindings.required_cfgs.contains(&COLOUR), colour);
        }
    }
}

#[test]
fn only_extended_containers_link_their_reader() {
    for (node, extended) in [
        ("column -exact-safe-area-extend=\"start end\"", true),
        ("view -exact-safe-area-extend=\"none\"", false),
        (
            "image \"symbol:star\" -exact-safe-area-extend=\"top\"",
            false,
        ),
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {node}\n")).unwrap();
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.configure_plan_providers(&plan, &serde_json::json!({}), (false, false, false))
            .unwrap();
        assert_eq!(own.config.box_edges, extended, "{node}");
        assert_eq!(
            crate::selection::image_edges(&plan),
            node.starts_with("image"),
            "{node}"
        );
    }
}

#[test]
fn only_box_lists_extend_the_transform_row() {
    let host = || {
        crate::build::native_session::Host::default()
            .appearance()
            .clock()
            .transform()
            .native_hints()
    };
    let animated = contract::compile("keyframes lean:\n  to transform=\"skewX(5deg)\"\ncomponent App:\n  view:\n    box animation=\"lean 1s\"\n").unwrap();
    let dir = tempfile::tempdir().unwrap();
    let (header, _) = scene_headers(false, false, true, true, false, false);
    std::fs::write(dir.path().join("Scene.h"), header).unwrap();
    let standalone = |plan: &exact_plan::Plan, lists: bool, transitions: bool, tilt: bool| {
        use crate::build::swift_link;
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.configure_plan_providers(plan, &serde_json::json!({}), (false, false, false))
            .unwrap();
        own.config.target = "aarch64-apple-ios".into();
        own.config.catalogue = "rust-native".into();
        own.config.piece = "session".into();
        let args = core_archive_recipe("out", &own.config, Some("links.rs")).unwrap();
        let mut sources = Vec::new();
        let hooks = swift_link::select_opt_in_hosts(
            plan,
            dir.path(),
            false,
            false,
            false,
            &mut sources,
            &own,
        )
        .unwrap();
        let bridge = swift_link::presenter_bridge(&own, &hooks, &mut sources);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("ListTransition.swift")),
            transitions
        );
        assert_eq!(bridge.contains("EXACT_BOX_TRANSFORMS"), lists);
        assert_eq!(bridge.contains("EXACT_LIST_TRANSITIONS"), transitions);
        assert_eq!(sources.iter().any(|p| p.ends_with("BoxTilt.swift")), tilt);
        assert_eq!(
            args.iter().any(|a| a.contains("exact_list_transitions")),
            transitions
        );
        if lists {
            let source = dir.path().join("bridge.c");
            let last = if transitions {
                "functions_count"
            } else {
                "pivot_y"
            };
            std::fs::write(&source, format!(
                "{bridge}#include \"Scene.h\"\n#include <stddef.h>\n_Static_assert(sizeof(ExactSceneTransform) == offsetof(ExactSceneTransform, {last}) + 4, \"transform stride\");"
            )).unwrap();
            assert!(std::process::Command::new("cc")
                .arg("-fsyntax-only")
                .arg(source)
                .status()
                .unwrap()
                .success());
        }
    };
    standalone(&animated, true, false, false);
    let separate = contract::compile(
        r#"component App:
  view:
    column:
      box transform="skewX(5deg)"
      text "Label" transition="transform 1s"
"#,
    )
    .unwrap();
    standalone(&separate, true, false, false);
    let mixed = contract::compile(
        r#"component App:
  view:
    column transform="rotateY(4deg)":
      box transform="skewX(5deg)" transition="transform 1s"
"#,
    )
    .unwrap();
    standalone(&mixed, true, true, true);
    let error = host().emit(&animated).err().expect("no embedded player");
    assert!(error.to_string().contains("`transform`"), "{error}");
    for (style, uses) in [
        ("", false),
        ("rotate=\"5deg\"", false),
        ("transform=\"skewX(5deg)\"", true),
        ("transform=\"rotateX(6deg)\"", true),
        ("transform=\"rotateY(6deg)\"", true),
        (
            r#"transform="skewX(5deg)" transition="transform 300ms""#,
            true,
        ),
    ] {
        let plan =
            contract::compile(&format!("component App:\n  view:\n    box {style}\n")).unwrap();
        let transitions = style.contains("transition=");
        let tilt = style.contains("rotateY") || style.contains("rotateX");
        standalone(&plan, uses, transitions, tilt);
        let bindings = host().emit(&plan).unwrap();
        assert_eq!(
            bindings
                .required_sources
                .iter()
                .any(|p| p.ends_with("BoxTilt.swift")),
            tilt
        );
        assert_eq!(
            bindings.required_cfgs.contains(&"exact_list_transitions"),
            transitions
        );
        assert_eq!(
            bindings
                .required_flags
                .iter()
                .any(|f| f == "-DEXACT_LIST_TRANSITIONS"),
            transitions
        );
        assert_eq!(
            bindings.required_cfgs.contains(&"exact_box_transforms"),
            uses
        );
        assert_eq!(
            bindings
                .required_flags
                .iter()
                .any(|f| f == "-DEXACT_BOX_TRANSFORMS"),
            uses
        );
        assert_eq!(
            bindings
                .required_sources
                .iter()
                .any(|p| p.ends_with("ListTransition.swift")),
            transitions
        );
        for name in ["BoxList.swift", "ListHit.swift"] {
            assert_eq!(
                bindings.required_sources.iter().any(|p| p.ends_with(name)),
                uses
            );
        }
    }
}

#[test]
fn only_layered_backgrounds_link_their_reader() {
    let dir = tempfile::tempdir().unwrap();
    for (image, layered) in [
        ("none", false),
        ("linear-gradient(red, blue)", false),
        ("radial-gradient(red, blue)", true),
        (
            "linear-gradient(red, blue), linear-gradient(red, blue)",
            true,
        ),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    view width=8 height=8 background-image=\"{image}\"\n"
        ))
        .unwrap();
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.configure_plan_providers(&plan, &serde_json::json!({}), (false, false, false))
            .unwrap();
        own.config.target = "aarch64-apple-ios".into();
        own.config.catalogue = "rust-native".into();
        own.config.piece = "session".into();
        let args = core_archive_recipe("out", &own.config, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter()
                .any(|arg| arg.contains("exact_background_layers")),
            layered,
            "{image}"
        );
        for canvas in [false, true] {
            assert!(
                crate::selection::style_refusals_for_product(&plan, false, canvas).is_empty(),
                "{image}, canvas={canvas}"
            );
            let mut sources = Vec::new();
            let hooks = crate::build::swift_link::select_opt_in_hosts(
                &plan,
                dir.path(),
                canvas,
                false,
                false,
                &mut sources,
                &own,
            )
            .unwrap();
            let mut bridge = String::new();
            hooks.link_background_layers(&mut bridge, &mut sources);
            assert_eq!(bridge.contains("EXACT_BACKGROUND_LAYERS"), layered);
            assert_eq!(
                sources
                    .iter()
                    .any(|p| p.ends_with("gradient/BackgroundLayers.swift")),
                layered,
                "{image}"
            );
            assert_eq!(
                sources
                    .iter()
                    .any(|p| p.ends_with("gradient/UIKitGradient.swift")),
                image != "none",
                "{image}, canvas={canvas}"
            );
        }
    }
}

fn catalogues() -> impl Iterator<Item = [bool; 6]> {
    (0..64).map(|flags| [1, 2, 4, 8, 16, 32].map(|bit| flags & bit != 0))
}

#[test]
fn vector_headers_use_the_publishers_kind_ids_with_and_without_images() {
    for flags in catalogues() {
        let [admission, vectors, native, typography, images, tier2] = flags;
        if !vectors {
            continue;
        }
        let (_, swift) = scene_headers(admission, vectors, native, typography, images, tier2);
        macro_rules! kind {
            ($name:ident) => {
                if images {
                    exact_scene_images::Kind::$name as u32
                } else {
                    exact_scene::Kind::$name as u32
                }
            };
        }
        for (name, value) in [
            ("svg", kind!(Svg)),
            ("progress", kind!(Progress)),
            ("nativeview", kind!(NativeView)),
        ] {
            let expected = format!("case `{name}` = {value}");
            assert!(
                swift.lines().any(|line| line == expected),
                "missing {expected} for {flags:?}"
            );
        }
    }
}

#[test]
fn headers_match_the_active_tables_for_all_64_catalogues() {
    for flags in catalogues() {
        let [admission, vectors, native, typography, images, tier2] = flags;
        let (h, swift) = scene_headers(admission, vectors, native, typography, images, tier2);
        assert_eq!(h.contains("ExactSceneGlyphLines"), tier2, "{flags:?}");
        assert_eq!(
            swift.contains(".glyphlines") || swift.contains("case `glyphlines`"),
            tier2,
            "{flags:?}"
        );
        assert_eq!(h.contains("ExactSceneImageSource"), images, "{flags:?}");
        assert_eq!(h.contains("ExactSceneVector"), vectors, "{flags:?}");
    }
}

fn version(swift: &str) -> u32 {
    swift
        .lines()
        .find_map(|line| line.strip_prefix("let sceneSchema: UInt32 = "))
        .unwrap()
        .parse()
        .unwrap()
}

#[test]
fn shortcuts_and_hints_select_independent_rows_without_the_native_catalogue() {
    for flags in catalogues() {
        let [false, vectors, false, typography, images, tier2] = flags else {
            continue;
        };
        let mode = if tier2 { Own::Tier2 } else { Own::Core };
        let mut own = Selected::of(&BuildAction::LinkOwn(mode));
        let [plain, keys, hints, both] = [0, 1, 2, 3].map(|mask| {
            let (shortcut, advisory) = (mask & 1 != 0, mask & 2 != 0);
            own.config.uikit.shortcut_rows = shortcut;
            own.config.button_hints = advisory;
            let (header, swift) = own.scene_headers(false, vectors, false, typography, images);
            for (name, enabled) in [("Shortcut", shortcut), ("AdvisoryTitle", advisory)] {
                assert_eq!(
                    header.contains(&format!("ExactScene{name}")),
                    enabled,
                    "{flags:?}"
                );
                let case = format!("case `{}`", name.to_lowercase());
                assert_eq!(swift.contains(&case), enabled, "{flags:?}");
            }
            assert!(!header.contains("ExactSceneMenuCommand"), "{flags:?}");
            assert!(!header.contains("ExactSceneChromeItem"), "{flags:?}");
            version(swift)
        });
        assert_eq!(plain ^ keys, 1 << 18, "{flags:?}");
        assert_eq!(plain ^ hints, 1 << 19, "{flags:?}");
        assert_eq!(both, keys | hints, "{flags:?}");
    }
}

#[test]
fn audio_changes_only_the_audio_bit_of_each_native_schema_version() {
    for flags in catalogues() {
        let [admission, vectors, true, true, images, tier2] = flags else {
            continue;
        };
        let mode = if tier2 { Own::Tier2 } else { Own::Core };
        let mut own = Selected::of(&BuildAction::LinkOwn(mode));
        let [plain, audio] = [false, true].map(|enabled| {
            own.config.playback.audio = enabled;
            own.config.button_hints = true;
            let (header, swift) = own.scene_headers(admission, vectors, true, true, images);
            assert!(header.contains("scroll_events"), "{flags:?}");
            assert!(header.contains("ExactSceneAdvisoryTitle"), "{flags:?}");
            assert_eq!(
                header.contains("ExactSceneAudioPlayback"),
                enabled,
                "{flags:?}"
            );
            version(swift)
        });
        assert_eq!(plain ^ audio, 1 << 16, "{flags:?}");
    }
}

#[test]
fn hatches_changes_only_the_hatches_bit_of_each_native_schema_version() {
    for flags in catalogues() {
        let [admission, vectors, true, true, images, tier2] = flags else {
            continue;
        };
        let mode = if tier2 { Own::Tier2 } else { Own::Core };
        let mut own = Selected::of(&BuildAction::LinkOwn(mode));
        let [plain, hatches] = [false, true].map(|enabled| {
            own.config.uikit.hatches = enabled;
            let (header, swift) = own.scene_headers(admission, vectors, true, true, images);
            assert!(header.contains("scroll_events"), "{flags:?}");
            assert_eq!(header.contains("ExactSceneHatch"), enabled, "{flags:?}");
            version(swift)
        });
        assert_eq!(plain ^ hatches, 1 << 17, "{flags:?}");
    }
}

#[test]
fn only_decorated_fields_link_the_span_reader_and_scene_rows() {
    let source = include_str!("../../tests/fields/decorations.contract");
    let plain = source
        .lines()
        .map(|line| line.split(" decorations=").next().unwrap())
        .collect::<Vec<_>>()
        .join("\n");
    let input = source.replace("textarea", "input");
    for (text, decorated) in [
        (plain.as_str(), false),
        (source, true),
        (input.as_str(), true),
    ] {
        let plan = contract::compile(text).unwrap();
        assert_eq!(!plan.theme.is_empty(), decorated);
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.select_app_providers(&plan, &serde_json::Value::Null, true)
            .unwrap();
        assert_eq!(own.config.field_decorations, decorated);
        let mut hooks = SwiftHooks {
            field: true,
            textarea: crate::selection::textarea(&plan),
            field_decorations: own.config.field_decorations,
            ..Default::default()
        };
        let mut sources = Vec::new();
        hooks.select_editors(false, false, &mut sources);
        let mut links = String::new();
        hooks.emit(&mut links);
        assert_eq!(
            links.contains("DecoratedTextArea"),
            decorated && hooks.textarea
        );
        assert_eq!(links.contains("UITextField)?.applyDecorations"), decorated);
        for name in ["FieldSpans.swift", "DecoratedField.swift"] {
            assert_eq!(
                sources.iter().any(|s| s.ends_with(name)),
                decorated,
                "{name}"
            );
        }
        assert_eq!(
            sources
                .iter()
                .any(|s| s.ends_with("DecoratedTextArea.swift")),
            decorated && hooks.textarea
        );
        own.config.catalogue = "rust-native".into();
        own.config.target = "aarch64-apple-ios".into();
        own.config.piece = "session".into();
        let args = core_archive_recipe("out", &own.config, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|a| a.contains("exact_field_decorations")),
            decorated
        );
        for audio in [false, true] {
            for hatches in [false, true] {
                own.config.playback.audio = audio;
                own.config.uikit.hatches = hatches;
                let (header, swift) = own.scene_headers(false, false, true, true, false);
                assert_eq!(header.contains("ExactSceneFieldDecorations"), decorated);
                assert_eq!(header.contains("ExactSceneFieldSpan"), decorated);
                assert_eq!(swift.contains("case `fielddecorations`"), decorated);
                assert_eq!(version(swift) & (1 << 21) != 0, decorated);
            }
        }
    }
}

#[test]
fn decorations_and_atom_faces_require_a_per_app_reader() {
    requires_a_per_app_reader(
        include_str!("../../tests/fields/decorations.contract"),
        "decorations",
        "decorations_unlinked",
    );
    requires_a_per_app_reader(
        include_str!("../../tests/fields/atoms.contract"),
        "atomFaces",
        "atom_faces_unlinked",
    );
}

/// Each UIKit product without a reader refuses the property by its name.
fn requires_a_per_app_reader(source: &str, prop: &str, reason: &str) {
    use exact_apple_stamp::{
        classify::{classify, ClassifyRequest, DevelopmentHost, Target},
        host_manifest::HostPackManifest,
        SdkTarget,
    };
    let plan = contract::compile(source).unwrap();
    let canvas =
        contract::compile(&format!("{source}      canvas surface=rectangle(2)\n")).unwrap();
    let app = tempfile::tempdir().unwrap();
    let dir = app.path();
    std::fs::write(dir.join("app.contract"), source).unwrap();
    std::fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"org.exact.test","name":"Test"}}"#,
    )
    .unwrap();
    let sdk = SdkTarget::Simulator;
    let stamp = classify(&ClassifyRequest {
        app_dir: dir,
        sdk,
        overrides: Default::default(),
        host_target: Target::MacArm64,
        host_env: Default::default(),
        development_host: Some(DevelopmentHost {
            manifest: &HostPackManifest::default_for(sdk),
            part_pin: None,
        }),
        keeps_secrets: false,
    })
    .unwrap();
    let refused = |p, path: &std::path::Path, origin| {
        crate::admit_ios_plan(p, path, origin).is_err_and(|errors| {
            errors
                .iter()
                .any(|e| e.key.as_deref().and_then(|k| k.strip_prefix("prop.")) == Some(prop))
        })
    };
    let select = |mode| {
        let mut own = Selected::of(&BuildAction::LinkOwn(mode));
        own.select_app_providers(&plan, &serde_json::Value::Null, true)
            .map(|()| own.config)
    };
    let shared = |mode| select(mode).is_err_and(|message| message.contains(prop));
    let mut archive = select(Own::Core).unwrap();
    archive.catalogue = "rust-native".into();
    archive.piece = "session".into();
    let no_links = core_archive_recipe("out", &archive, None)
        .is_err_and(|e| e.to_string().contains("per-app links"));
    let drawers = crate::root().join("apple/tool/tests/canvas/resident");
    let world = crate::root().join("apps/vector-swarm");
    let unlinked = stamp.native_reasons.iter().any(|r| r.kind == reason);
    let refusals = [
        ("origin", refused(&plan, dir, true)),
        ("Canvas", refused(&canvas, &drawers, false)),
        ("world", refused(&plan, &world, false)),
        ("stamp", !stamp.stampable && unlinked),
        ("seed", shared(Own::Seed)),
        ("dynamic core", shared(Own::DynamicCore)),
        ("no links", no_links),
    ];
    assert!(refusals.iter().all(|(_, refused)| *refused), "{refusals:?}");
}

#[test]
fn only_atom_faces_link_the_pill_and_the_image_loader() {
    let source = include_str!("../../tests/fields/atoms.contract");
    let without = |source: &str| {
        let source = source.replace(" atomFaces=faces", "");
        source.replace(" atomFaces=[]", "")
    };
    let fields = include_str!("../../tests/fields/field-atoms.contract");
    let (plain, plain_fields) = (
        without(source),
        without(fields).replace(" atoms=\"who at\"", ""),
    );
    for (text, fields, atoms) in [
        (plain.as_str(), plain_fields.as_str(), false),
        (source, fields, true),
    ] {
        let plan = contract::compile(text).unwrap();
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.select_app_providers(&plan, &serde_json::Value::Null, true)
            .unwrap();
        let mut sources = Vec::new();
        crate::build::swift_link::text_sources(&mut sources, true, true, &plan, None);
        let copied = &mut SwiftHooks::default();
        crate::build::swift_hooks::window_hooks::attach_effect_hosts(
            copied,
            &plan,
            false,
            false,
            &mut sources,
        );
        for file in ["AtomPill.swift", "AtomText.swift", "AtomCopy.swift"] {
            assert_eq!(sources.iter().any(|s| s.ends_with(file)), atoms, "{file}");
        }
        assert_eq!(own.image_readers(&plan, false, None).0, atoms);
        for resident in [false, true] {
            let mut hooks = SwiftHooks {
                resident,
                ..SwiftHooks::default()
            };
            let fields = contract::compile(fields).unwrap();
            hooks.select_plan_readers(&fields, &own, false);
            assert_eq!(hooks.field_atoms, atoms, "resident: {resident}");
        }
        own.config.catalogue = "rust-native".into();
        own.config.target = "aarch64-apple-ios".into();
        own.config.piece = "session".into();
        let args = core_archive_recipe("out", &own.config, Some("links.rs")).unwrap();
        assert_eq!(args.iter().any(|a| a.contains("exact_inline_atoms")), atoms);
    }
    // The glyph engine lays out a Tier-2 paragraph without the pill's room.
    let plan = contract::compile(source).unwrap();
    let tier2 = Selected::of(&BuildAction::LinkOwn(Own::Tier2)).select_app_providers(
        &plan,
        &serde_json::Value::Null,
        true,
    );
    assert!(tier2.is_err_and(|message| message.contains("atomFaces")));
}

#[test]
fn sparse_readers_link_independently() {
    let shelf = include_str!("../../tests/nested_paging/shelf.contract");
    for (margin, zoom, hover) in [
        (false, false, false),
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let source = if hover {
            "component App:\n  view:\n    view width=40 height=40:\n      :hover:\n        background-color=\"#9ac6ff\"\n".to_owned()
        } else if zoom {
            include_str!("../../tests/gestures/scroll-zoom/app.contract").to_owned()
        } else if margin {
            shelf.to_owned()
        } else {
            shelf.replace(" -exact-scroll-clip-margin=8", "")
        };
        let plan = contract::compile(&source).unwrap();
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.configure_plan_providers(&plan, &serde_json::json!({}), (false, false, false))
            .unwrap();
        own.config.target = "aarch64-apple-ios".into();
        own.config.catalogue = "rust-native".into();
        own.config.piece = "session".into();
        let args = core_archive_recipe("out", &own.config, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_hover_look")),
            hover
        );
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_scroll_clip")),
            margin
        );
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_scroll_zoom")),
            zoom
        );
    }
}

#[test]
fn embedded_hover_with_a_shadow_links_the_presenter_once() {
    use crate::build::{hover_look::link_input, native_session::Host};

    let plan = contract::compile(
        r##"component App:
  view:
    view width=40 height=40 box-shadow="0 2px 6px #000000":
      :hover:
        background-color="#9ac6ff"
        opacity=0.5
"##,
    )
    .unwrap();
    let host = Host::default()
        .appearance()
        .native_hints()
        .box_shadow()
        .hover()
        .visual_effects()
        .emit(&plan)
        .unwrap();
    let presenters = host
        .required_sources
        .iter()
        .filter(|file| file.ends_with("hover/HoverLook.swift"));
    assert_eq!(presenters.count(), 1);
    assert!(host.swift.starts_with("import UIKit\n"));
    assert_eq!(host.swift.matches("func outerShadowLayers").count(), 1);
    assert_eq!(host.swift.matches("import UIKit").count(), 1);
    assert!(!host.swift.contains("import QuartzCore"));
    assert!(!host.header.contains("install_hover_receiver"));

    let mut sources = Vec::new();
    assert!(!link_input(&plan, false, &mut sources));
    assert!(sources
        .iter()
        .any(|file| file.ends_with("hover/Hover.swift")));

    let handler = contract::compile(
        r#"component App:
  state on = false
  action over(entered: bool):
    on = entered
  view:
    view hover=over
"#,
    )
    .unwrap();
    assert!(link_input(&handler, false, &mut Vec::new()));
}
