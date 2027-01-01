use super::*;

#[test]
fn an_ios_update_needs_the_menu_picture_reader() {
    let source = r#"component App:
  state picked = false
  action pick:
    picked = true
  view:
    column:
      image "assets/mark.png" alt=""
      button "Open" popovertarget="more"
      column id="more" popover="auto" role="menu":
        button press=pick popovertarget="more" popovertargetaction="hide":
          image "symbol:star" alt=""
          text "Choose"
"#;
    let (before, installed) = drawing(source);
    let (after, update) = drawing(&source.replace("symbol:star", "assets/mark.png"));
    let needs = &update.linked_capabilities;
    let refused = stage(&installed.linked_capabilities, &after, needs.clone());
    assert!(refused.contains("host.ios.v1.menu_pictures"), "{refused}");
    let reason = check_ios_update(Some(&before), &after, &installed).unwrap_err();
    assert!(reason.contains("menu pictures"), "{reason}");
    check_ios_update(Some(&before), &after, &update).unwrap();
    assert_eq!(stage(needs, &after, needs.clone()), "staged");
}

#[test]
fn a_signed_update_needs_row_toggle_reporting() {
    let source = include_str!("../../tests/delivery/search.contract");
    let before = contract::compile(source).unwrap();
    let after =
        contract::compile(&source.replace("delete=go", "delete=go toggle=changed")).unwrap();
    let needed = ios_needs(&after);
    let refused = stage(&ios_needs(&before), &after, needed.clone());
    assert!(refused.contains("swipe_toggles"), "{refused}");
    assert_eq!(stage(&needed, &after, needed.clone()), "staged");
    let legacy = signed::Fixture::new().manifest(&[]);
    let reason = check_ios_update(Some(&before), &after, &legacy).unwrap_err();
    assert!(reason.contains("handlers.swipe-toggle"), "{reason}");
    check_ios_update(Some(&after), &after, &legacy).unwrap();
}

#[test]
fn an_ios_update_needs_the_window_counter_in_the_binary() {
    let plan = contract::compile(
        r#"type Counts = { late: number }
component App:
  resource frames = exactFrames() as shape Counts
  view:
    text `${frames.late}`
"#,
    )
    .unwrap();
    let needs = ios_needs(&plan);
    let mut update = signed::Fixture::new().manifest(&[]);
    update.linked_capabilities.clear();
    let error = check_ios_update(None, &plan, &update).unwrap_err();
    assert!(error.contains("exactFrames()"), "{error}");
    check_ios_update(Some(&plan), &plan, &update).unwrap();
    assert_ne!(stage(&Names::new(), &plan, needs.clone()), "staged");
    assert_eq!(stage(&needs, &plan, needs.clone()), "staged");
}

#[test]
fn only_a_binary_with_a_store_can_stage_a_secret_call() {
    use crate::build::{core_product::Own, prebuilt_reader_tests::Linked};
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"org.example.notes","name":"Notes"}}"#,
    )
    .unwrap();
    let source = app.join("app.contract");
    fs::write(&source, "component App:\n  view:\n    text \"Ready\"\n").unwrap();
    let plan = contract::compile_path(&source).unwrap();
    let script = exact_js_ibex_compile::compile_module(
        "app.ts",
        "export function label() { return 'Ready' }",
    )
    .unwrap();
    let linked = |bytes: &[u8], delivery| {
        fs::write(app.join("app.ibc"), bytes).unwrap();
        let build = Linked::of(
            BuildAction::LinkOwn(Own::Core),
            Options::release(true),
            &source,
            &Default::default(),
        )
        .unwrap();
        let out = build.out.path();
        for file in ["Links.swift", "Links.h"] {
            let links = fs::read_to_string(out.join(file)).unwrap();
            assert_eq!(
                links.contains("exact_ibex_update_loads("),
                delivery,
                "{file}"
            );
        }
        fs::read(out.join("Notes.app/delivery.json"))
            .ok()
            .map(|boot| {
                serde_json::from_slice::<exact_delivery::DeliveryBootstrap>(&boot)
                    .unwrap()
                    .linked_capabilities
            })
    };
    assert!(linked(&script.bytes, false).is_none());
    fs::write(
        app.join("delivery.json"),
        bootstrap(&signed_root()).to_string(),
    )
    .unwrap();
    let plain = linked(&script.bytes, true).unwrap();
    let kept = script.with_secret_grants(&["secret.keep example".into()]);
    let needed = linked(&kept.bytes, true).unwrap();
    let reason = stage(&plain, &plan, needed.clone());
    assert!(reason.contains("exact:secrets"), "{reason}");
    assert_eq!(stage(&needed, &plan, needed.clone()), "staged");
}

#[test]
fn an_ios_update_needs_the_screen_orientation_reader() {
    let screen = |field: &str, ty: &str| {
        contract::compile(&format!(
            "type Screen = {{ {field}: {ty} }}\ncomponent App:\n  resource v = exactViewport() as shape Screen\n  view:\n    text `${{v.{field}}}`\n"
        )).unwrap()
    };
    let width = screen("width", "number");
    let kind = screen("orientationType", "string");
    let angle = screen("orientationAngle", "number");
    let installed = ios_needs(&width);
    let check = |next: &exact_plan::Plan, fields: &[&str]| {
        let mut update = signed::Fixture::new().manifest(&[]);
        let error = check_ios_update(Some(&width), next, &update).unwrap_err();
        assert!(fields.iter().all(|field| error.contains(field)), "{error}");
        update.linked_capabilities = ios_needs(next);
        check_ios_update(Some(&width), next, &update).unwrap();
    };
    let glass = screen("liquidGlassAvailable", "bool");
    let needs = ios_needs(&glass);
    assert!(stage(&installed, &glass, needs.clone()).contains("glass_availability"));
    assert_eq!(stage(&needs, &glass, needs.clone()), "staged");
    check(&glass, &["liquidGlassAvailable"]);
    for next in [&angle, &kind] {
        let needs = ios_needs(next);
        let refusal = stage(&installed, next, needs.clone());
        assert!(refusal.contains("screen_turn"), "{refusal}");
        assert_eq!(stage(&ios_needs(&angle), next, needs.clone()), "staged");
        check(next, &["orientationType", "orientationAngle"]);
    }
}

#[test]
fn field_defaults_need_no_capability() {
    let compile = |persist: &str, default: &str| {
        contract::compile(&format!(
        "type Item = {{ id: number, rating: number{default} }}\ncomponent App:\n  state cart: Item[5] = []{persist}\n  view:\n    text cart.length.toString()\n"
    )).unwrap()
    };
    let ordinary = compile("", " = 4");
    let saved = compile(" persist", " = 4");
    let old = compile(" persist", "");
    const WITHOUT_DEFAULTS: u128 = u128::MAX & !exact_plan::table_id::DEFAULT_MASK;
    assert!(exact_plan::Plan::decode_admitted::<WITHOUT_DEFAULTS>(&old.encode()).is_ok());
    assert!(exact_plan::Plan::decode_admitted::<WITHOUT_DEFAULTS>(&saved.encode()).is_err());
    let manifest = signed::Fixture::new().manifest(&[]);
    for prior in [&ordinary, &saved] {
        assert_eq!(
            stage(&ios_needs(prior), &saved, ios_needs(&saved)),
            "staged"
        );
        check_ios_update(Some(prior), &saved, &manifest).unwrap();
    }
    assert!(check_ios_update(Some(&old), &saved, &manifest)
        .unwrap_err()
        .contains("new iOS build"));
    check_ios_update(None, &saved, &manifest).unwrap();
}

#[test]
fn an_ios_update_needs_model_calls_in_the_installed_game() {
    let source = r#"component App:
  mutation shown as shape bool
  action open:
    send shown = unloadModel("world", "stage")
  view:
    column:
      canvas surface=world()
      button "Open" press=open
"#;
    let (before, installed) = drawing("component App:\n  view:\n    canvas surface=world()\n");
    for change in [
        source.to_owned(),
        source.replace(
            "unloadModel(\"world\", \"stage\")",
            "loadModel(\"world\", \"stage\", \"https://example.org/fox.model\")",
        ),
    ] {
        let (after, update) = drawing(&change);
        let reason = check_ios_update(Some(&before), &after, &installed).unwrap_err();
        assert!(reason.contains("loadModel"), "{reason}");
        let needed = update.linked_capabilities.clone();
        let refused = stage(&installed.linked_capabilities, &after, needed.clone());
        assert!(refused.contains("world_models"), "{refused}");
        check_ios_update(Some(&before), &after, &update).unwrap();
        assert_eq!(stage(&needed, &after, needed.clone()), "staged");
    }
}

#[test]
fn only_the_linked_release_leaves_an_expression_record_beside_the_app() {
    use core_product::{Own, Selected};
    let plan =
        contract::compile("component App:\n  state n = 1\n  view:\n    text \"Count\" padding-top=\"env(safe-area-inset-top)\"\n").unwrap();
    let mut linked = Selected::of(&BuildAction::LinkOwn(Own::Core));
    linked
        .register(
            &plan,
            None,
            false,
            false,
            false,
            false,
            &mut String::new(),
            &mut String::new(),
        )
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("App.app");
    fs::create_dir(&bundle).unwrap();
    let executable = bundle.join("App");
    fs::write(&executable, b"release").unwrap();
    let product = Product {
        bundle,
        executable,
        identifier: "app".into(),
        executable_bytes: 7,
        bundle_bytes: 7,
        ledger: BTreeMap::new(),
    };
    let path = dir.path().join(EXPRESSION_RECORD);
    fs::hard_link(&product.executable, &path).unwrap();
    fs::write(dir.path().join("app.c"), "EXACT_EXPORT(App, caption);").unwrap();
    let mut hooks = swift_hooks::SwiftHooks {
        delivery: swift_hooks::DeliveryHooks::View,
        ..Default::default()
    };
    for (code, script, sends) in [
        (true, false, true),
        (true, true, true),
        (false, true, true),
        (false, true, false),
    ] {
        hooks.app_code = code;
        hooks.ibex_carrier = script;
        hooks.app_http = sends;
        let mut swift = String::new();
        hooks.emit(&mut swift);
        record_links(
            &product,
            Some(b"bootstrap"),
            linked.delivery.as_ref(),
            &hooks,
            dir.path(),
            None,
            false,
        )
        .unwrap();
        let record: BuildRecord = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        assert_eq!(record.reads_script, script);
        let names = record.compiled_sources.as_ref().unwrap();
        if code {
            assert_eq!(names, &["caption"]);
        } else {
            assert!(names.is_empty());
        }
        assert_eq!(record.app_http, Some(script && sends));
        assert_eq!(swift.contains(APP_HTTP_STUB), !(script && sends));
    }
    let record: BuildRecord = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    assert!(!record.links.bodies.is_empty());
    assert!(!record.links.styles.is_empty());
    record
        .each_missing_style(&plan, |name, _| panic!("missing {name}"))
        .unwrap();
    assert_eq!(
        record.executable_sha256,
        format!("{:x}", Sha256::digest(b"release"))
    );
    assert_eq!(
        record.bootstrap_sha256.unwrap(),
        format!("{:x}", Sha256::digest(b"bootstrap"))
    );
    assert_eq!(fs::read(&product.executable).unwrap(), b"release");
    assert!(!product.bundle.join(EXPRESSION_RECORD).exists());
    record_links(&product, None, None, &hooks, dir.path(), None, false).unwrap();
    assert!(!path.exists());
}

#[test]
fn delivery_links_only_the_lookups_the_app_uses() {
    for (script, vectors) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut swift = String::new();
        let mut hooks = swift_hooks::SwiftHooks {
            delivery: swift_hooks::DeliveryHooks::Account { script },
            vectors,
            ..Default::default()
        };
        hooks.emit(&mut swift);
        assert!(swift.contains("exact_delivery_check_stage("));
        let archive = |hooks: &swift_hooks::SwiftHooks| {
            let stage = Stage::of(hooks, false);
            let target = catalogue::target(false);
            archive_variant(target, "delivery", None, false, stage)
                .unwrap()
                .1
        };
        let args = archive(&hooks);
        assert!(args.iter().any(|a| a == "--no-default-features"));
        assert_eq!(args.iter().any(|a| a == "script"), script);
        assert_eq!(args.iter().any(|a| a == "vectors"), vectors);
        // Only an app with a collection looks for its plan under that name.
        assert!(args.iter().any(|a| a == "origin"));
        hooks.delivery = swift_hooks::DeliveryHooks::View;
        let view = archive(&hooks);
        assert!(!view.iter().any(|a| a == "origin"));
        // Two builds at a time must not replace each other's archive.
        let folder = |args: &[String]| {
            let at = args.iter().position(|a| a == "--target-dir").unwrap();
            args[at + 1].clone()
        };
        assert_ne!(folder(&args), folder(&view));
    }
}

#[test]
fn signed_pictures_need_a_reader_and_keep_their_vectors() {
    let (plan, mut update) = drawing(
        r#"component App:
  view:
    column:
      image "./assets/mark.png" alt=""
      image "./assets//icon.svg" alt=""
      image "assets/./cover" alt=""
      svg width=24 height=24 viewBox="0 0 24 24":
        path d="M5 12h14"
"#,
    );
    let capability = "host.ios.v1.pictures";
    let mut old = update.linked_capabilities.clone();
    assert!(old.remove(capability));
    assert!(stage(&old, &plan, update.linked_capabilities.clone()).contains(capability));
    for path in [
        "assets/mark.png",
        "assets/cover",
        "ExactImages/assets/icon.svg.3x.png",
    ] {
        update.assets.insert(path.into(), blob(b"image"));
        check_ios_update(None, &plan, &update).unwrap();
        update.linked_capabilities.remove(capability);
        let error = check_ios_update(Some(&plan), &plan, &update).unwrap_err();
        assert!(
            error.contains(capability) && error.contains(path),
            "{error}"
        );
        update.linked_capabilities.insert(capability.into());
        update.assets.remove(path);
    }
    update.assets.remove("vectors.bin");
    assert!(check_ios_update(None, &plan, &update)
        .unwrap_err()
        .contains("vectors.bin"));
}

#[test]
fn signed_pictures_ignore_unrelated_files() {
    for (source, computed) in [(r#""assets/mark.png""#, false), ("(name)", true)] {
        let (plan, mut update) = drawing(&format!(
            r#"component App:
  state name = ""
  action edit(v: string):
    name = v
  view:
    column:
      input value=name input=edit aria-label="Image"
      image {source}
"#
        ));
        assert!(update.linked_capabilities.remove(PICTURES));
        let png = b"\x89PNG\r\n\x1a\n";
        update.assets.insert("assets/cover".into(), blob(png));
        let result = check_prepared_ios_update(Some(&plan), &plan, &update, &|file| {
            assert!(computed);
            assert_eq!(file, blob(png));
            Ok(png.to_vec())
        });
        if computed {
            assert!(result.unwrap_err().contains("assets/cover"));
        } else {
            result.unwrap();
        }
        update.assets.remove("assets/cover");
        for path in [
            "assets/greeting.txt",
            "assets/theme.wav",
            "assets/body.ttf",
            "assets/other.png",
        ] {
            update.assets.insert(path.into(), blob(b"file"));
            let result = check_ios_update(Some(&plan), &plan, &update);
            if computed && path.ends_with(".png") {
                assert!(result.unwrap_err().contains(PICTURES));
            } else {
                result.unwrap();
            }
        }
    }
}

#[test]
fn signed_pictures_need_no_reader_without_a_delivered_picture() {
    for name in [
        "symbol:star",
        "https://example.com/mark.png",
        "assets/mark.png",
    ] {
        let (plan, mut update) =
            drawing(&format!("component App:\n  view:\n    image \"{name}\"\n"));
        update.linked_capabilities.remove(PICTURES);
        check_ios_update(None, &plan, &update).unwrap();
    }
}

#[test]
fn signed_pictures_select_only_page_assets() {
    for (node, needed) in [
        (r#"image "symbol:star""#, false),
        (r#"image "https://example.com/mark.png""#, false),
        (r#"text "Hi""#, false),
        (r#"image "data:image/png;base64,AA==" alt="""#, false),
        (r#"image "assets/cover""#, true),
        (r#"image "./assets/mark.png""#, true),
    ] {
        let (plan, mut update) = drawing(&format!("component App:\n  view:\n    {node}\n"));
        let selected = update.linked_capabilities.remove(PICTURES);
        assert_eq!(selected, needed, "{node}");
        update
            .assets
            .insert("assets/other.png".into(), blob(b"icon"));
        update
            .assets
            .insert("ExactImages/assets/other.svg.png".into(), blob(b"icon"));
        check_ios_update(Some(&plan), &plan, &update).unwrap();
        for delivery in [
            swift_hooks::DeliveryHooks::View,
            swift_hooks::DeliveryHooks::None,
        ] {
            let mut hooks = swift_hooks::SwiftHooks {
                images: images::uses_images(&plan),
                delivery,
                ..Default::default()
            };
            hooks.select_image_readers(&plan, false);
            let mut swift = String::new();
            hooks.emit(&mut swift);
            assert_eq!(
                swift.contains("func deliveryOwner("),
                needed && delivery == swift_hooks::DeliveryHooks::View,
                "{node}"
            );
            assert_eq!(
                swift.contains("func releasePictureReader("),
                needed && delivery == swift_hooks::DeliveryHooks::View,
                "{node}"
            );
        }
    }
}

#[test]
fn an_ios_update_needs_the_button_symbol_reader() {
    let source = r#"component App:
  view:
    column:
      button buttonStyle="plain":
        text "Play"
      image "symbol:play-fill"
"#;
    let (before, installed) = drawing(source);
    for face in [r#"image "symbol:play-fill""#, "progress"] {
        let (after, update) = drawing(&source.replace(
            r#"      image "symbol:play-fill""#,
            &format!("        {face}"),
        ));
        let needs = &update.linked_capabilities;
        let result = check_ios_update(Some(&before), &after, &installed);
        let refused = stage(&installed.linked_capabilities, &after, needs.clone());
        assert!(
            refused.contains("host.ios.v1.button_symbols"),
            "{refused}, {result:?}"
        );
        let mut legacy = update.clone();
        assert!(legacy.linked_capabilities.remove(BUTTON_SYMBOLS));
        check_ios_update(Some(&after), &after, &legacy).unwrap();
        let old = &legacy.linked_capabilities;
        assert_eq!(stage(old, &after, old.clone()), "staged");
        for refusal in [result, check_ios_update(None, &after, &installed)] {
            let reason = refusal.unwrap_err();
            assert!(reason.contains("button symbol"), "{reason}");
            assert!(reason.contains("progress"), "{reason}");
        }
        check_ios_update(Some(&before), &after, &update).unwrap();
        assert_eq!(stage(needs, &after, needs.clone()), "staged");
    }
}

#[test]
fn a_direct_import_needs_the_installed_function_and_signature() {
    use exact_js_api::direct::{DirectFunction, DirectReturn, DirectTrailer};
    let plan = contract::compile("component App:\n  resource total = price() as shape number\n  view:\n    text `${total}`\n").unwrap();
    let mut record = BuildRecord::new(
        b"release",
        None,
        LinkedValues::collect(&plan, false, true).unwrap(),
    );
    record.reads_script = true;
    record.compiled_sources = Some(vec![]);
    let text =
        "import { cost } from 'exact:app';\nfunction price() { return cost(); }\nexport { price };";
    let range = text.rfind("export {").unwrap()..text.len();
    let bindings = [("price".into(), "price".into())];
    let input = exact_js_ibex_compile::BundleInput::admit(text, range.clone(), &bindings)
        .unwrap()
        .with_direct_app();
    let trailer = DirectTrailer {
        tables: vec![],
        functions: vec![DirectFunction {
            name: "cost".into(),
            params: vec![],
            ret: DirectReturn::Number,
        }],
    };
    let ibc = exact_js_ibex_compile::compile_bundle("app.mjs", &input, Some(range))
        .unwrap()
        .with_direct_trailer(&trailer)
        .bytes;
    let reason = record.check_sources(&plan, Some(&ibc)).unwrap_err();
    assert!(reason.contains("cost"), "{reason}");
    record.direct_functions = Some(vec![("cost".into(), "0".repeat(64))]);
    let reason = record.check_sources(&plan, Some(&ibc)).unwrap_err();
    assert!(
        reason.contains("cost") && reason.contains("types"),
        "{reason}"
    );
    record.direct_functions = Some(vec![("cost".into(), trailer.functions[0].digest())]);
    record.check_sources(&plan, Some(&ibc)).unwrap();
}
