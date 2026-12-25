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
    for (images, area) in [(false, ""), (true, r#"position-area="right""#)] {
        let plan = crate::build::scene_headers::panel(area);
        let side = !area.is_empty();
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.configure_plan_providers(&plan, &serde_json::json!({}), (false, false, false))
            .unwrap();
        own.config.target = "aarch64-apple-ios".into();
        own.config.catalogue = "rust-native".into();
        own.config.piece = "session".into();
        let args = crate::build::core_archive_recipe("out", &own.config, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_popover_side")),
            side
        );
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
        hooks.link_popover_side(&mut bridge, &mut sources);
        assert_eq!(
            sources.iter().any(|p| p.ends_with("PopoverSide.swift")),
            side
        );
        let bytes = if side { 36 } else { 32 };
        let (h, _) = scene_headers(false, true, true, true, images, false);
        std::fs::write(dir.path().join("Scene.h"), h).unwrap();
        let source = dir.path().join("bridge.c");
        bridge += "#include \"Session.h\"\n#ifdef IMAGES\nvoid check(void) { (void)&exact_images_sizes; }\n#endif\n";
        bridge +=
            &format!("_Static_assert(sizeof(ExactSceneDialog) == {bytes}, \"Dialog layout\");\n");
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
        let mut sources = Vec::new();
        let hooks = crate::build::swift_link::select_opt_in_hosts(
            &plan,
            dir.path(),
            false,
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
            own.config.shortcut_rows = shortcut;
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
            assert!(header.contains("drag_start"), "{flags:?}");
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
            own.config.hatches = enabled;
            let (header, swift) = own.scene_headers(admission, vectors, true, true, images);
            assert!(header.contains("drag_start"), "{flags:?}");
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
    for (text, decorated) in [(plain.as_str(), false), (source, true)] {
        let plan = contract::compile(text).unwrap();
        assert_eq!(!plan.theme.is_empty(), decorated);
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.select_app_providers(&plan, &serde_json::Value::Null, true)
            .unwrap();
        assert_eq!(own.config.field_decorations, decorated);
        let mut hooks = SwiftHooks {
            field: true,
            textarea: true,
            field_decorations: own.config.field_decorations,
            ..Default::default()
        };
        let mut sources = Vec::new();
        hooks.select_editors(false, false, &mut sources);
        let mut links = String::new();
        hooks.emit(&mut links);
        assert_eq!(links.contains("DecoratedTextArea"), decorated);
        assert_eq!(
            sources
                .iter()
                .any(|s| s.ends_with("DecoratedTextArea.swift")),
            decorated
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
                own.config.hatches = hatches;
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
        crate::build::swift_link::text_sources(&mut sources, true, true, &plan, false);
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
