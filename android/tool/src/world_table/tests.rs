use super::*;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap()
}

#[test]
fn world_stem_strips_exact_game_prefix_and_validates_names() {
    assert_eq!(world_stem("exact-game-plant-life").unwrap(), "plant-life");
    assert_eq!(world_stem("exact-game-drift").unwrap(), "drift");
    assert_eq!(world_stem("exact-game-greybox").unwrap(), "greybox");
    assert_eq!(world_stem("exact-game-custom").unwrap(), "custom");
    assert_eq!(world_stem("chronobounce").unwrap(), "chronobounce");
    assert!(world_stem("").is_err());
    assert!(world_stem("9bad").is_err());
    assert!(world_stem("../escape").is_err());
}

#[test]
fn seeded_unsupported_or_malformed_worlds_declarations_fail_closed() {
    // UI-only cases return Ok(None).
    assert_eq!(parse_worlds_value(&serde_json::json!({})).unwrap(), None);
    assert_eq!(
        parse_worlds_value(&serde_json::json!({ "worlds": null })).unwrap(),
        None
    );
    assert_eq!(
        parse_worlds_value(&serde_json::json!({ "worlds": {} })).unwrap(),
        None
    );

    let malformed = serde_json::json!({
        "worlds": {"world": "chronobounce"},
        "host": {"android": {"glesFallback": "yes"}}
    });
    assert!(parse_worlds_value(&malformed)
        .unwrap_err()
        .contains("host.android.glesFallback"));

    // Valid single "world" succeeds, with multi-touch only when the app opts it in.
    for (names, multi_touch) in [
        (serde_json::json!(null), false),
        (serde_json::json!([]), false),
        (serde_json::json!(["world"]), true),
    ] {
        assert_eq!(
            parse_worlds_value(&serde_json::json!({
                "worlds": { "world": "exact-game-plant-life" },
                "multiTouchWorlds": names
            }))
            .unwrap(),
            Some(WorldSpec {
                package: "exact-game-plant-life".into(),
                stem: "plant-life".into(),
                multi_touch,
                gles_fallback: false,
            })
        );
    }

    let pair =
        serde_json::json!({"worlds": {"world": "exact-game-drift", "other": "exact-game-drift"}});
    assert_eq!(parse_worlds_value(&pair).unwrap().unwrap().stem, "drift");
    let mut touch = pair;
    touch["worlds"]["other"] = serde_json::json!(" exact-game-drift ");
    touch["multiTouchWorlds"] = serde_json::json!(["other"]);
    assert!(parse_worlds_value(&touch).unwrap().unwrap().multi_touch);
    for bad in [
        serde_json::json!({ "worlds": { "world": "game", " other ": "game" } }),
        serde_json::json!({ "worlds": { "world": "game", "other": "game", "third": "game" } }),
        serde_json::json!({ "worlds": { "world": "game", "": "game" } }),
        serde_json::json!({ "worlds": { "garden": "exact-game-plant-life" } }),
        serde_json::json!({ "worlds": { "world": "exact-game-plant-life", "extra": "exact-game-drift" } }),
        serde_json::json!({ "worlds": ["exact-game-plant-life"] }),
        serde_json::json!({ "worlds": { "world": 42 } }),
        serde_json::json!({ "worlds": { "world": "" } }),
    ] {
        assert!(
            parse_worlds_value(&bad).is_err(),
            "expected fail-closed refusal for {bad}"
        );
    }
}

#[test]
fn generated_plant_life_world_table_links_only_plant_life_without_drift_greybox_or_apple_world() {
    let ws = root();
    let tmp = tempfile::tempdir().unwrap();
    let gen = generate_world_table(&ws, &ws.join("apps/plant-life"), tmp.path())
        .unwrap()
        .expect("plant-life declares a world");
    assert_eq!(gen.spec.package, "exact-game-plant-life");
    assert_eq!(gen.spec.stem, "plant-life");

    let cargo_toml = fs::read_to_string(&gen.manifest).unwrap();
    let lib_rs = fs::read_to_string(tmp.path().join("src/lib.rs")).unwrap();
    assert!(
        cargo_toml.contains("exact-game-plant-life ="),
        "{cargo_toml}"
    );
    assert!(
        cargo_toml.contains("features = [\"frame-pacing\"]"),
        "{cargo_toml}"
    );
    assert!(!cargo_toml.contains("exact-game-drift"), "{cargo_toml}");
    assert!(!cargo_toml.contains("exact-game-greybox"), "{cargo_toml}");
    assert!(!cargo_toml.contains("exact-apple-world"), "{cargo_toml}");
    assert!(
        lib_rs.contains("exact_game_plant_life::hosted_world"),
        "{lib_rs}"
    );
    assert!(lib_rs.contains("EXACT_VULKAN_BUNDLE_SHA256"), "{lib_rs}");
    assert!(lib_rs.contains("open_aaudio_stream"), "{lib_rs}");
    assert!(lib_rs.contains("fn open_audio("), "{lib_rs}");
    assert!(!lib_rs.contains("exact_game_drift"), "{lib_rs}");
    assert!(!lib_rs.contains("exact_game_greybox"), "{lib_rs}");

    // Hello app generates None (0 B world cost).
    let hello_tmp = tempfile::tempdir().unwrap();
    assert!(
        generate_world_table(&ws, &ws.join("apps/hello"), hello_tmp.path())
            .unwrap()
            .is_none()
    );
}

#[test]
fn only_android_model_sends_link_the_preview_worker() {
    let ws = root();
    let app = tempfile::tempdir().unwrap();
    let out = app.path().join("table");
    let declare = |game: &str, gles: bool| {
        fs::write(
            app.path().join("app.json"),
            serde_json::json!({
                "worlds": {"world": format!("exact-game-{game}")},
                "host": {"android": {"glesFallback": gles}}
            })
            .to_string(),
        )
        .unwrap();
    };
    let source = r#"type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  mutation shown as shape bool
  action choose:
    send shown = loadModel("world", "stage", "https://example.org/cup.model")
  view:
    column:
      canvas surface=world() width=80 height=48
      button "Choose" press=choose
"#;
    for (body, enabled, gles) in [
        (source.to_owned(), true, false),
        (
            source.replace(
                "loadModel(\"world\", \"stage\", \"https://example.org/cup.model\")",
                "unloadModel(\"world\", \"stage\")",
            ),
            true,
            true,
        ),
        (
            source.replace("    send ", "    if page.platform == \"web\":\n      send "),
            false,
            false,
        ),
    ] {
        declare("model-preview", gles);
        let plan = contract::compile(&body).unwrap();
        let verify = |classes: &[&str], symbols: &str| {
            let dex = classes.iter().map(|s| s.to_string()).collect();
            crate::hybrid_verify::jni::surfaces(false, &plan, &dex, symbols)
        };
        let worker = "dev.exact.shell.WorldModels";
        let downloads = "dev.exact.shell.ModelDownloads";
        let bridge = "exact.android.WorldModelNative";
        let calls = ["take", "answer"].map(|method| {
            format!("0000000000001000 T Java_exact_android_WorldModelNative_{method}\n")
        });
        let symbols = calls.concat();
        if enabled {
            verify(&[worker, bridge], &symbols).unwrap();
            verify(&[worker, bridge, downloads], &symbols).unwrap();
            for (missing, kept) in [(worker, bridge), (bridge, worker)] {
                assert!(verify(&[kept], &symbols).unwrap_err().contains(missing));
            }
            for kept in &calls {
                assert!(verify(&[worker, bridge], kept)
                    .unwrap_err()
                    .contains("WorldModelNative_"));
            }
        } else {
            verify(&[], "").unwrap();
            for class in [worker, downloads, bridge] {
                assert!(verify(&[class], "").unwrap_err().contains(class));
            }
            for extra in &calls {
                assert!(verify(&[], extra)
                    .unwrap_err()
                    .contains("WorldModelNative_"));
            }
        }
        let generated = generate(&ws, app.path(), &out, sends_models(&plan).unwrap())
            .unwrap()
            .unwrap();
        let cargo = fs::read_to_string(generated.manifest).unwrap();
        let lib = fs::read_to_string(out.join("src/lib.rs")).unwrap();
        let dependency = cargo
            .lines()
            .find(|line| line.starts_with("exact-game-android = "))
            .unwrap();
        assert_eq!(dependency.contains("\"models\""), enabled);
        assert_eq!(dependency.contains("\"gles-fallback\""), gles);
        assert_eq!(lib.contains("const GLES:"), gles);
        assert_eq!(lib.contains("const PLACES:"), enabled);
        assert_eq!(
            lib.contains("Some(exact_game_model_preview::places)"),
            enabled
        );
        assert!(lib.contains("Some(exact_game_model_preview::hosted_world_with_assets)"));
    }
    declare("plant-life", false);
    let plan = contract::compile(source).unwrap();
    let why = generate(&ws, app.path(), &out, sends_models(&plan).unwrap()).unwrap_err();
    assert!(
        why.contains("exact-game-plant-life") && why.contains("models"),
        "{why}"
    );
}

#[test]
fn model_sends_need_the_android_game_even_when_another_canvas_exists() {
    use serde_json::json;
    let game = json!({"worlds": {"world": "exact-game-model-preview"}});
    let plain = json!({"surfaces": {"world": "preview::Drawer"}});
    let source = r#"type Page = { platform: string }
component App:
  resource page = exactPage() as shape Page
  mutation shown as shape bool queue
  action choose:
    send shown = unloadModel("world", page.platform)
    send shown = loadModel("other", "world", page.platform)
  view:
    column:
      canvas surface=world() width=80 height=48
      canvas surface=other() width=80 height=48
      button "Choose" press=choose
"#;
    let valid = source.replace(r#"loadModel("other""#, r#"loadModel("world""#);
    let bad_clear = valid.replace(r#"unloadModel("world""#, r#"unloadModel("other""#);
    for (body, call) in [(source, "loadModel"), (&bad_clear, "unloadModel")] {
        let plan = contract::compile(body).unwrap();
        let pair = json!({"worlds": {"world": "exact-game-model-preview", "other": "exact-game-model-preview"}});
        surfaces::admit(&pair, &plan).unwrap();
        assert!(downloads_models(&plan).unwrap());
        let why = surfaces::admit(&game, &plan).unwrap_err();
        assert!(
            why.contains(call) && why.contains("other") && why.contains("worlds.world"),
            "{why}"
        );
    }
    let branched = valid.replace(
        r#""world", page.platform)"#,
        r#""world", match failure(shown) { case some(why) => why.message, case none => page.platform })"#,
    );
    surfaces::admit(&game, &contract::compile(&branched).unwrap()).unwrap();
    let guarded = source.replace(
        "    send shown = load",
        "    if page.platform == \"web\":\n      send shown = load",
    );
    let plan = contract::compile(&guarded).unwrap();
    assert!(!downloads_models(&plan).unwrap());
    surfaces::admit(&game, &plan).unwrap();
    let both = contract::compile(&valid).unwrap();
    for app in [plain, json!({}), json!({"worlds": {}})] {
        let why = surfaces::admit(&app, &both).unwrap_err();
        assert!(why.contains("Android loadModel needs a game"), "{why}");
        let why = surfaces::admit(&app, &plan).unwrap_err();
        assert!(
            why.contains("unloadModel needs a game") && why.contains("worlds.world"),
            "{why}"
        );
    }
}

#[test]
fn two_canvases_share_the_standalone_bake() {
    let app = tempfile::tempdir().unwrap();
    std::fs::write(
        app.path().join("app.json"),
        r#"{"worlds":{"world":"exact-game-drift","other":"exact-game-drift"}}"#,
    )
    .unwrap();
    let plan = contract::compile(
        r#"component App:
  state both = true
  action toggle:
    both = !both
  view:
    column:
      button "Toggle" press=toggle
      canvas surface=world() width="100%" height=220
      if both:
        canvas surface=other() width="100%" height=220
"#,
    )
    .unwrap();
    check_world(app.path(), &plan).unwrap();
}
