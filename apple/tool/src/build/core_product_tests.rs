use super::*;

#[path = "core_product_admission_tests.rs"]
mod admission;
#[path = "core_product_button_tests.rs"]
mod buttons;
#[path = "core_product_recipe_tests.rs"]
pub(super) mod recipes;
#[path = "visible_visits_tests.rs"]
mod visible_visits;
use recipes::{recipe, recipe_with_options};

impl Selected {
    pub(in crate::build) fn select_plan_providers(
        &mut self,
        plan: &exact_plan::Plan,
        manifest: &serde_json::Value,
        app_dir: &Path,
        flags: (bool, bool, bool),
    ) -> Result<()> {
        self.packages = native_views::local::ios(plan, app_dir)?;
        self.configure_plan_providers(plan, manifest, flags)
    }
}

pub(in crate::build) fn command(
    out: &Path,
    options: Options,
    selected: (&str, &str),
    product: &Selected,
) -> Result<(std::process::Command, Vec<String>)> {
    let plan = product.ios_plan(
        options.development,
        (selected.0, catalogue::target(options.simulator), selected.1),
        false,
    );
    archive_command(out, &plan, product.links.as_deref())
}

#[test]
fn seeded_manifest_id_survives_directory_changes_and_rejects_invalid_names() {
    use publication::{identifier, manifest_id};
    let sim = Options::release(true);
    let action = BuildAction::LinkPath {
        core: true,
        out: None,
    };
    let strict = BuildAction::LinkSimulatorApp;
    let core = BuildAction::LinkOwn(Own::Core);
    let manifest = |id: &str| contract::Manifest {
        id: id.into(),
        json: serde_json::json!({"app":{"id":id}}),
        ..Default::default()
    };
    for path in [&action, &strict] {
        assert!(Selected::of(path).is_core());
        for id in ["notes", "org.example_bad", "org..notes"] {
            assert!(manifest_id(path, &manifest(id), sim).is_err(), "{id}");
        }
    }
    let mut app = manifest("org.example.notes");
    let empty = contract::Manifest::default();
    assert_eq!(manifest_id(&action, &empty, sim).unwrap(), None);
    assert!(manifest_id(&strict, &empty, sim).is_err());
    let mut dev = sim;
    dev.development = true;
    let id = manifest_id(&action, &app, dev).unwrap();
    assert_eq!(id.as_ref(), Some(&app.id));
    for directory in ["checkout", "copy"] {
        let recipe = (directory, "-core", "release");
        let id = manifest_id(&action, &app, sim).unwrap();
        assert_eq!(identifier(id, recipe, None, None), "org.example.notes");
        let isolated = manifest_id(&core, &app, sim).unwrap();
        assert_eq!(
            identifier(isolated, recipe, None, None),
            format!("org.exact.skeleton.{directory}-core.release")
        );
    }
    app.json["host"]["ios"]["bundleId"] = "org.example.2048-ios".into();
    let device = manifest_id(&core, &app, Options::release(false)).unwrap();
    assert_eq!(device.as_deref(), Some("org.example.2048-ios"));
    assert_eq!(manifest_id(&action, &app, sim).unwrap(), device);
    assert_eq!(manifest_id(&strict, &app, sim).unwrap(), device);
    assert_eq!(manifest_id(&core, &app, sim).unwrap(), None);
}

#[test]
fn auto_promoted_tier2_omits_stress_lab_while_explicit_tier2_includes_it() {
    let mut promoted = Selected::of(&BuildAction::LinkOwn(Own::Core));
    assert!(promoted.promote_tier2());
    let explicit = Selected::of(&BuildAction::LinkOwn(Own::Tier2));
    let plan = contract::compile_path(&root().join("apps/hello/app.contract")).unwrap();
    for (mut product, stress_lab) in [(promoted, false), (explicit, true)] {
        assert!(product.is_tier2());
        assert_eq!(product.has_tier2_stress_lab(), stress_lab);
        let (header, _) = register(&mut product, &plan, false, false, false, ("", ""));
        assert!(header.contains("exact_session_font_ref"));
        assert_eq!(header.contains("exact_session_stress_prepare"), stress_lab);
    }
}

#[test]
fn dynamic_recipe_is_isolated_from_per_app_core_products() {
    for development in [false, true] {
        for piece in ["session", "shown"] {
            let args = recipe(
                "out",
                "aarch64-apple-ios",
                development,
                "rust",
                piece,
                false,
                false,
                Some("links.rs"),
            );
            assert!(!args.iter().any(|a| a.contains(DYNAMIC)), "{args:?}");
            for cfg in [
                IOS_DEVELOPMENT,
                "exact_core_development",
                "exact_preview_clock",
            ] {
                assert_eq!(args.iter().any(|a| a.contains(cfg)), development, "{cfg}");
            }
        }
    }
    let mut host = Selected::of(&BuildAction::LinkOwn(Own::DynamicCore));
    for delivery in [true, false] {
        host.config.uikit.delivery_check = delivery;
        let flags = ios_dynamic_recipe("out", "aarch64-apple-ios", ("rust", "session"), &host);
        assert_eq!(flags.join(" ").contains("exact_delivery_check"), delivery);
    }
    let dev = ios_dynamic_recipe(
        "out",
        "aarch64-apple-ios",
        ("rust-typography", "inputs"),
        &host,
    );
    for cfg in [
        SELECTS,
        DYNAMIC,
        IOS_DEVELOPMENT,
        "exact_preview_clock",
        "exact_typography",
        "exact_pointer_samples",
        "exact_split_detail_bar",
        "exact_update_refusals",
        "exact_layout_pan",
    ] {
        assert!(dev.iter().any(|a| a.contains(cfg)), "{cfg} in {dev:?}");
    }
    let phone = ios_dynamic_recipe(
        "out",
        "aarch64-apple-ios",
        ("rust-typography", "inputs"),
        &Selected::of(&BuildAction::PhoneHost),
    );
    let saves = |arg: &String| arg.contains("exact_phone_saves");
    assert!(phone.iter().any(saves));
    assert!(!dev.iter().any(saves));
    assert!(!dev.iter().any(|a| a.contains(NO_STD)), "{dev:?}");
    assert!(dev.iter().any(|a| a == "exact-apple-inputs"), "{dev:?}");
    host.config.images = true;
    let dev_img = ios_dynamic_recipe(
        "out",
        "aarch64-apple-ios",
        ("rust-vectors-admission-images", "inputs"),
        &host,
    );
    let flags = dev_img
        .iter()
        .find(|arg| arg.starts_with("build.rustflags="))
        .unwrap();
    for cfg in [
        "exact_typography",
        "exact_native",
        "exact_scene_admission",
        "exact_apple_markdown",
        "exact_advisory",
        "exact_vectors",
        "exact_vector_images",
        "exact_canvas_images",
        "exact_bound_path",
        "exact_vector_clips",
        "exact_vector_gradients",
        "exact_file_input",
        "exact_mac_file_drops",
        "exact_file_cancel",
        "exact_file_error",
        "exact_slider_neutral",
        "exact_select_push",
        "exact_slider_thumbless",
        "exact_select_wheel",
        "exact_slider_limits",
        "exact_suggestions",
        "exact_arrangement",
        "exact_date_input",
        "exact_date_metrics",
        "exact_button_metrics",
        "exact_multiple_dates",
        "exact_search_tokens",
        "exact_color_input",
        "exact_wall_clock",
        "exact_page",
        "exact_live_options",
    ] {
        assert_eq!(flags.matches(&format!("'{cfg}'")).count(), 1, "{flags}");
        assert!(flags.contains(&format!("'--cfg','{cfg}'")), "{flags}");
    }
}

/// The reference app links no engine, so neither build of the pair exists for it.
#[test]
fn the_reference_app_has_no_engine_to_choose() {
    for (build, named) in [
        (build_core as fn(Options) -> Result<Product>, "core"),
        (build_core_seed, "core-seed"),
    ] {
        let refusal = build(Options {
            simulator: false,
            development: false,
            reference: true,
        })
        .map(|product| product.identifier)
        .unwrap_err();
        let refusal = format!("{refusal:?}");
        assert!(
            refusal.contains("reference") && refusal.contains(named),
            "{refusal}"
        );
    }
}

#[test]
fn the_archive_is_the_one_cargo_reports_for_the_session() {
    let artifact = |name: &str, file: &str| {
        serde_json::json!({"reason": "compiler-artifact", "target": {"name": name},
            "filenames": [file]})
        .to_string()
    };
    let messages = [
        artifact("exact_kernel", "/t/libexact_kernel.rlib"),
        "not a message".to_owned(),
        artifact("exact_apple_session", "/t/libexact_apple_session.rlib"),
        artifact("exact_apple_session", "/t/libexact_apple_session.a"),
    ]
    .join("\n");
    let archive = artifact_archive(&messages, "exact_apple_session").unwrap();
    assert_eq!(archive, Path::new("/t/libexact_apple_session.a"));
    assert_eq!(
        artifact_archive(
            &artifact("exact_kernel", "/t/libexact_kernel.a"),
            "exact_apple_session"
        ),
        None
    );
}

#[test]
fn the_first_compile_of_each_macos_host_says_that_it_takes_minutes() {
    let temp = tempfile::tempdir().unwrap();
    let mut plan = CoreArchivePlan::default();
    assert_eq!(first_host(&plan, &temp.path().join("new")), None);
    plan.appkit_host = true;
    for tier2 in [false, true] {
        plan.tier2 = tier2;
        let first = first_host(&plan, &core_directory(temp.path(), tier2)).unwrap();
        assert!(first.contains("a few minutes the first time"), "{first}");
        assert_eq!(first.contains("text"), tier2, "{first}");
        assert_eq!(first_host(&plan, temp.path()), None);
    }
}

#[test]
fn a_macos_host_that_is_compiled_again_says_which_features_changed() {
    let recipe = |flag: &str| format!("rustc --cfg=exact_core_links {flag}\nlinks");
    let (plain, focus) = (recipe(""), recipe("--cfg=exact_mac_focus"));
    assert_eq!(host_again(None, &focus), None);
    assert_eq!(host_again(Some(&focus), &focus), None);
    for (last, now) in [(&plain, &focus), (&focus, &plain)] {
        let why = host_again(Some(last), now).unwrap();
        assert!(why.contains("other features (mac focus)."), "{why}");
        assert!(!why.contains("--release"), "{why}");
    }
    let why = host_again(Some(&plain), &(plain.clone() + " of a scroller")).unwrap();
    assert!(
        why.contains("one of them, or a value in one, changed."),
        "{why}"
    );
    assert!(
        why.ends_with("without --release compiles nothing after such an edit"),
        "{why}"
    );
}

#[test]
fn only_a_dedicated_core_product_generates_plan_specific_links() {
    let source = root().join("apps/hello/app.contract");
    let plan = contract::compile_path_mapped(&source).unwrap().0;
    for own in [None, Some(Own::Seed), Some(Own::Core)] {
        let mut selected = Selected::of(&own.map_or(BuildAction::Link, BuildAction::LinkOwn));
        let (header, registry) = register(
            &mut selected,
            &plan,
            false,
            false,
            false,
            ("header", "registry"),
        );
        let core = own == Some(Own::Core);
        assert_eq!(selected.links.is_some(), core, "{}", selected.suffix());
        assert_eq!(selected.is_some(), own.is_some());
        assert_eq!(header.is_empty(), core);
        assert_eq!(registry.contains("exact_links_"), false);
        assert_eq!(registry.contains(OPENS), core);
    }
}

/// Only the fixed text profile shares the core cfg. No catalogue depends on app source.
#[test]
fn neither_publisher_of_prebuilt_archives_builds_the_core_product() {
    let names = |recipe: &[String]| {
        recipe
            .iter()
            .any(|arg| arg.contains(SELECTS) || arg.contains(NO_STD) || arg.contains(DIRECTORY))
    };
    let own = "target/skelios/device-hello-core-release/rust-core";
    for links in [Some("links.rs"), None] {
        assert!(names(&recipe(
            own,
            "aarch64-apple-ios",
            false,
            "rust",
            "session",
            false,
            false,
            links
        )));
    }
    for simulator in [true, false] {
        let catalogue = archive_recipes(simulator);
        assert_eq!(catalogue.len(), 50);
        let mut fixed = catalogue.iter().filter(|recipe| names(recipe));
        let text = fixed.next().unwrap();
        assert!(text.iter().any(|arg| arg == "exact-apple-session"));
        assert!(text.iter().any(|arg| arg == "target/skelios/rust"));
        assert!(text.iter().any(|arg| arg.contains("exact_text_root")));
        assert!(fixed.next().is_none());
    }
    use ResidentKind::{Calls, Canvas, CanvasCalls, Core};
    for kind in [Core, Calls, Canvas, CanvasCalls] {
        let recipe = prebuilt::Recipe::new(kind);
        for development in [false, true] {
            let flags = [
                recipe.rust_flags(development, None),
                recipe.archive().to_owned(),
            ];
            assert!(!names(&flags), "{flags:?}");
        }
    }
}

#[test]
fn every_other_product_links_the_catalogue_archive() {
    let selected = Selected::of(&BuildAction::Link);
    assert_eq!((selected.is_some(), selected.suffix()), (false, ""));
    let options = Options {
        development: true,
        ..Options::release(false)
    };
    let archive = selected
        .archive(
            Path::new("/out"),
            options,
            Path::new("/catalogue"),
            ("rust-typography", "aarch64-apple-ios", "transport"),
            false,
        )
        .unwrap();
    assert_eq!(
        archive,
        Path::new(
            "/catalogue/rust-typography/aarch64-apple-ios/release/libexact_apple_transport.a"
        )
    );
    let own = Selected::of(&BuildAction::LinkOwn(Own::Seed));
    assert_eq!((own.is_some(), own.suffix()), (true, "-core-seed"));
}

/// The observed link is a product of its own beside the shipping one, and it alone is
/// observed and named on a device.
#[test]
fn only_the_observed_link_reports_a_mark() {
    let list = || plist("id", false, false);
    let marks = |selected: &Selected| {
        let mut sources = vec![];
        selected.mark(&mut sources);
        !sources.is_empty()
    };
    for (own, name) in [(Own::Core, "core"), (Own::Seed, "core-seed")] {
        let shipping = Selected::of(&BuildAction::LinkOwn(own));
        assert!(!shipping.observed);
        assert_eq!(shipping.suffix(), format!("-{name}"));
        assert_eq!(shipping.named(list()), list());
        assert!(!marks(&shipping));
        let observed = Selected::of(&BuildAction::LinkObserved(own));
        assert!(observed.observed && observed.is_some());
        assert_eq!(observed.suffix(), format!("-{name}-observed"));
        assert!(marks(&observed));
        let named = observed.named(list());
        let key = format!("<key>ExactObserved</key><string>{name}</string></dict></plist>");
        assert!(named.contains(&key), "{named}");
    }
    let every_other = Selected::of(&BuildAction::Link);
    assert_eq!(every_other.named(list()), list());
    assert!(!marks(&every_other));
}

/// Worlds combined with gestures or Tier-2 keep `--cfg exact_apple_world` (never
/// bypassed to a non-world archive) and require `_exact_snapshot_admits_canvas` at
/// link time while non-canvas products emit zero canvas linker flags (`P9`).
#[test]
fn standalone_tier2_promotion_refuses_origin_and_canvas_instead_of_clobbering_links() {
    let admission = include_str!("admission.rs");
    assert!(
        admission.contains("if origin.is_some() || has_canvas {"),
        "standalone Tier-2 auto-promotion must gate out origin and canvas products"
    );
    assert!(
        admission.contains("products do not link Tier-2 text archives yet"),
        "origin and canvas Tier-2 plans must fail closed with an explicit refusal"
    );
}

#[test]
fn selection_ancestry_covers_compiled_once_component_uses_and_slots() {
    let source = r##"component App:
  state show = true
  action tap:
    show = !show
  view:
    column:
      button appearance="none" press=tap:
        Icon(label="a")
      button appearance="none" press=tap:
        Icon(label="b")
      button appearance="none" press=tap:
        Icon(label="c")
      box aria-hidden="true":
        Icon(label="d")
      box aria-hidden="true":
        Icon(label="e")
      column:
        FieldSlot():
          input value="" aria-label="Prompt"
      column:
        FieldSlot():
          input value="" aria-label="Prompt2"
      if show:
        svg viewBox="0 0 10 10" width="10" height="10":
          path d="M0 0 L10 10" stroke="#000" stroke-width=2

component Icon(label: string):
  derive caption = `${label}!`
  view:
    row:
      text caption
      image "https://example.com/icon.png" alt="icon"

component FieldSlot:
  slot
  view:
    column:
      box role="alertdialog":
        children
      box:
        children
"##;
    let plan = contract::compile_at_tier(source, contract::ComponentTier::Frames).unwrap();
    assert!(!plan.component_defs.is_empty() && !plan.component_uses.is_empty());
    assert!(crate::selection::image_control_hit(&plan));
    assert!(crate::selection::accessibility_hidden(&plan));
    assert!(crate::selection::prompt_fields(&plan));
    let sites = crate::selection::vector_sites(&plan);
    assert!(plan.nodes.iter().enumerate().any(|(i, n)| {
        n.node_type == exact_schema::NodeType::SvgPath as u8 && sites.contains(&(i as u32))
    }));

    let slot_src = r#"component App:
  view:
    column:
      W0():
        input value="" aria-label="Prompt"
      W0():
        text "B"

component W0:
  slot
  view:
    column:
      W1():
        children
      W1():
        children

component W1:
  slot
  view:
    row:
      children
      children
"#;
    let slot_plan = contract::compile_at_tier(slot_src, contract::ComponentTier::Frames).unwrap();
    assert!(!slot_plan.component_slots.is_empty());
    let slot_parents: std::collections::BTreeSet<u32> = slot_plan
        .component_slots
        .iter()
        .filter_map(|sl| sl.parent.map(|p| p.0))
        .collect();
    assert!(slot_plan.nodes.iter().enumerate().any(|(i, n)| {
        n.node_type == exact_schema::NodeType::TextInput as u8
            && exact_apple_stamp::classify::ancestor_nodes(
                &slot_plan,
                Some(exact_plan::NodesId(i as u32)),
                None,
            )
            .into_iter()
            .any(|p| slot_parents.contains(&p.0))
    }));
}

#[test]
fn worlds_with_gestures_preserve_world_cfg_and_canvas_link_guard() {
    let world_gestures = recipe_with_options(
        "out",
        "aarch64-apple-ios",
        false,
        "rust-native",
        "inputs",
        false,
        true,
        false,
        true,
        false,
        false,
        Some("links.rs"),
    );
    assert!(
        world_gestures
            .iter()
            .any(|a| a.contains("exact_apple_world")),
        "{world_gestures:?}"
    );
    assert!(
        world_gestures
            .windows(2)
            .any(|w| w[0] == "--features" && w[1] == "exact-apple-session/gestures"),
        "{world_gestures:?}"
    );
    assert!(!world_gestures.iter().any(|a| a.contains(NO_STD)));

    let world_tier2_gestures = recipe_with_options(
        "out",
        "aarch64-apple-ios",
        false,
        "rust-native",
        "session",
        false,
        true,
        true,
        true,
        false,
        false,
        Some("links.rs"),
    );
    assert!(
        world_tier2_gestures
            .iter()
            .any(|a| a.contains("exact_apple_world") && a.contains(TIER2_TEXT)),
        "{world_tier2_gestures:?}"
    );
    assert!(
        world_tier2_gestures
            .windows(2)
            .any(|w| w[0] == "--features" && w[1] == "tier2-text,gestures"),
        "{world_tier2_gestures:?}"
    );

    let mut hello_args = Vec::new();
    Selected::of(&BuildAction::Link).link_frameworks(false, true, &mut hello_args);
    assert!(
        !hello_args.iter().any(|a| a.contains("admits_canvas")),
        "{hello_args:?}"
    );

    let mut world_sel = Selected::of(&BuildAction::Link);
    world_sel.set_worlds(true);
    let mut world_args = Vec::new();
    world_sel.link_frameworks(false, true, &mut world_args);
    assert!(
        world_args
            .windows(2)
            .any(|w| w[0] == "-u" && w[1] == "_exact_snapshot_admits_canvas")
            || world_args
                .windows(4)
                .any(|w| w[1] == "-u" && w[3] == "_exact_snapshot_admits_canvas"),
        "{world_args:?}"
    );

    // Seeded (W1): a Canvas/World executable missing `exact_snapshot_admits_canvas`
    // must fail verification, and a non-canvas executable carrying it must fail too.
    let seeded_missing = publication::verify_executable_markers(
        &crate::selection::SymbolIndex::parse("T _exact_snapshot_create\n").unwrap(),
        b"",
        publication::MarkerExpectations {
            flavor: "release",
            platform: "device",
            development: false,
            reference: false,
            resident: false,
            launch_marks: false,
            notes_checks: false,
            observed: false,
            own_observed: false,
            admits_canvas: true,
            sites_symbol: "exact_session_development_sites",
        },
    );
    assert!(
        seeded_missing
            .unwrap_err()
            .to_string()
            .contains("exact_snapshot_admits_canvas"),
        "seeded non-canvas archive for a world build must be refused"
    );
    let seeded_leaked = publication::verify_executable_markers(
        &crate::selection::SymbolIndex::parse("T _exact_snapshot_admits_canvas\n").unwrap(),
        b"",
        publication::MarkerExpectations {
            flavor: "release",
            platform: "device",
            development: false,
            reference: false,
            resident: false,
            launch_marks: false,
            notes_checks: false,
            observed: false,
            own_observed: false,
            admits_canvas: false,
            sites_symbol: "exact_session_development_sites",
        },
    );
    assert!(
        seeded_leaked
            .unwrap_err()
            .to_string()
            .contains("exact_snapshot_admits_canvas"),
        "non-canvas build must not carry exact_snapshot_admits_canvas"
    );
}

#[test]
fn unchanged_core_links_keep_cargos_input_timestamp() {
    let dir = tempfile::tempdir().unwrap();
    let generate = |source| core_links(dir.path(), source).unwrap();
    let path = generate("first");
    let file = fs::File::options().write(true).open(&path).unwrap();
    let stamp = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    file.set_modified(stamp).unwrap();
    generate("first");
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), stamp);
    generate("other");
    assert_eq!(fs::read_to_string(path).unwrap(), "other");
}

fn register(
    product: &mut Selected,
    plan: &exact_plan::Plan,
    images: bool,
    hints: bool,
    admission: bool,
    initial: (&str, &str),
) -> (String, String) {
    let (mut header, mut registry) = (initial.0.to_owned(), initial.1.to_owned());
    product
        .register(
            plan,
            None,
            false,
            images,
            hints,
            admission,
            &mut header,
            &mut registry,
        )
        .unwrap();
    if let Some(keys) = &product.delivery {
        launch_link_tests::check_expression_record(product.links.as_ref().unwrap(), &keys.bodies);
    }
    (header, registry)
}

pub(in crate::build) fn registered_product(
    plan: &exact_plan::Plan,
    own: Own,
    hints: bool,
    admission: bool,
) -> Selected {
    let mut product = Selected::of(&BuildAction::LinkOwn(own));
    register(&mut product, plan, false, hints, admission, ("", ""));
    product
}

#[test]
fn markdown_menu_survives_core_registration() {
    let plan = contract::compile(
        "component App\n  state body = \"\"\n  view\n    textarea bind=body markup=\"markdown\" aria-label=\"Note\"\n",
    ).unwrap();
    for product in [Own::Core, Own::Tier2, Own::DynamicCore] {
        let mut selected = Selected::of(&BuildAction::LinkOwn(product));
        let (mut header, _) = register(&mut selected, &plan, false, true, false, ("catalogue", ""));
        swift_hooks::link_markdown(
            crate::selection::markdown_editor(&plan),
            exact_core_plan::field_atoms(&plan),
            false,
            &mut Vec::new(),
            &mut header,
        );
        assert!(!header.contains("catalogue"));
        for name in ["exact_mac_markdown(", "exact_mac_markdown_free("] {
            assert_eq!(header.matches(name).count(), 1, "{name} in {header}");
        }
    }
}

fn registered_links(plan: &exact_plan::Plan, own: Own) -> String {
    registered_product(plan, own, false, false).links.unwrap()
}

#[test]
fn only_nested_text_selects_paragraph_presentation() {
    for (source, nested) in [
        ("    text \"Hello\"", false),
        ("    column:\n      text \"One\"\n      text \"Two\"", false),
        ("    text:\n      text \"One\"\n      text \"Two\"", true),
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n{source}\n")).unwrap();
        assert_eq!(
            crate::selection::inline_paragraphs(&plan),
            nested,
            "{source}"
        );
    }
}

#[test]
fn ios_products_bake_appearance_pairs_and_preserve_transparent_ink() {
    let source = r#"component App:
  view:
    column:
      text "Continent" color="-exact-secondary-label"
      text "Invisible" color="transparent"
"#;
    let plan = contract::compile(source).unwrap();
    let zero = contract::compile(&source.replace("transparent", "#00000000")).unwrap();
    crate::admit_ios_plan(&plan, &root().join("apps/hello"), false).unwrap();
    let pair = format!("ColorPair({:?})", [0x3c3c4399_u32, 0xebebf599]);
    for own in [Own::Core, Own::Tier2] {
        let links = registered_links(&plan, own);
        assert!(links
            .lines()
            .any(|arm| arm.contains("\"-exact-secondary-label\"") && arm.contains(&pair)));
        assert_eq!(links, registered_links(&zero, own));
    }
}

#[test]
fn ios_hello_links_are_byte_identical_without_semantic_colours() {
    let plan = contract::compile_path(&root().join("apps/hello/app.contract")).unwrap();
    let reference = exact_core_link::emit_native(&plan, false, false, false, false).unwrap();
    assert_eq!(registered_links(&plan, Own::Core), reference);
}

fn native_archive_args(app: &exact_plan::Plan, hints: bool) -> Vec<String> {
    let own = registered_product(app, Own::Core, hints, true);
    let plan = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "session"), true);
    core_archive_recipe("out", &plan, Some("links.rs")).unwrap()
}

#[test]
fn only_a_pinch_handler_links_its_reports() {
    for handler in ["", "pinch=zoom", "pinchrelease=zoom"] {
        let plan = contract::compile(&format!(
            r#"component App:
  state size = 1
  action zoom(scale: number, x: number, y: number):
    size = scale
  view:
    column gesture="pinch" {handler}:
      text `${{size}}`
"#
        ))
        .unwrap();
        let args = native_archive_args(&plan, false);
        assert_eq!(
            args.iter().any(|arg| arg.contains("exact_pinch")),
            !handler.is_empty(),
            "{args:?}"
        );
    }
}

#[test]
fn only_a_foreground_event_links_the_emission_entry() {
    let fixtures = root().join("modules/packages/notifications/tests");
    for (fixture, hears) in [("shows", true), ("clicks", false)] {
        let dir = fixtures.join(fixture);
        let contract::PortCompiled::Ordinary(plan, _) =
            contract::compile_path_ported_for_target(&dir.join("app.contract"), "ios").unwrap()
        else {
            panic!("expected an ordinary app")
        };
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        own.select_plan_providers(&plan, &serde_json::Value::Null, &dir, (false, false, false))
            .unwrap();
        let archive = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "session"), true);
        assert!(archive.app_modules);
        assert_eq!(
            archive
                .product_rustflags()
                .contains(&"exact_module_emissions"),
            hears
        );
    }
}

#[test]
fn a_window_listener_selects_a_shown_key_session_without_fields() {
    for (event, expect) in [
        ("", false),
        ("keydown=read", true),
        ("keycapture=read", true),
    ] {
        let source = format!(
            "component App:\n  state last = \"\"\n  action read(k: string):\n    last = k\n  view:\n    column {event}:\n      text \"Page\"\n"
        );
        let app = contract::compile(&source).unwrap();
        let hints = crate::selection::native_hints(&app);
        let shown = crate::build::captured_inputs::CapturedInputs::for_plan(
            &app, false, false, false, false,
        );
        assert_eq!(hints, expect);
        assert_eq!(shown.is_some_and(|inputs| inputs.shown), expect);
        assert_eq!(
            crate::build::session_archive::SessionArchive::for_plan(&app, false, None)
                .is_some_and(|archive| archive.key_routes),
            expect
        );
        let args = native_archive_args(&app, hints);
        assert_eq!(args.iter().any(|a| a.contains("exact_key_routes")), expect);
    }
}

#[test]
fn a_separator_that_stops_a_key_selects_the_route_at_runtime() {
    let plan = contract::compile(
        r#"component App:
  action move(k: string):
    stopPropagation()
  view:
    view role="separator" tabindex=0 keydown=move
"#,
    )
    .unwrap();
    assert!(crate::selection::separator_keys(&plan));
    let archive =
        crate::build::session_archive::SessionArchive::for_plan(&plan, false, None).unwrap();
    assert!(archive.key_routes);
}

#[test]
fn only_a_split_with_a_detail_header_links_its_bar_and_sidebar_button() {
    use crate::build::prebuilt_reader_tests::split_header;
    let title = "header:\n  h2 \"All Decks\"";
    for (detail, body, linked) in [
        ("", title, false),
        ("empty=Decks", "text \"Pick a deck\"", false),
        ("default=all", title, true),
        ("empty=Decks", title, true),
        (
            "empty=Decks",
            "header appearance=\"none\":\n  h2 \"Inline\"",
            false,
        ),
        (
            "default=all",
            "column:\n  header:\n    h2 \"Nested\"",
            false,
        ),
        (
            "default=all",
            "text \"First\"\nheader:\n  h2 \"Later\"",
            false,
        ),
        (
            "default=all",
            "head title=\"Library\"\nheader:\n  h2 \"All Decks\"",
            true,
        ),
    ] {
        let plan = contract::compile(&split_header(detail, body)).unwrap();
        let args = native_archive_args(&plan, false);
        let bar = args
            .iter()
            .any(|arg| arg.contains("exact_split_detail_bar"));
        let sidebar = swift_hooks::owner_policy(&plan).split_detail_bar;
        assert_eq!((bar, sidebar), (linked, linked), "{detail} {body}");
    }
}

#[test]
fn bar_menu_reader_only_enters_selected_products() {
    let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
    for enabled in [false, true] {
        own.config.uikit.bar_menus = enabled;
        own.config.header_default = enabled;
        own.config.bar_axis = enabled;
        own.config.bar_priority = enabled;
        own.config.bar_groups = enabled;
        own.config.bar_placement = enabled;
        own.config.back_display = enabled;
        own.config.uikit.leading_titles = !enabled;
        own.config.uikit.bar_customization = enabled;
        own.config.uikit.title_editor = enabled;
        own.config.title_segments = enabled;
        own.config.uikit.title_group = enabled;
        own.config.uikit.sheet_stops = enabled;
        own.config.uikit.shared_elements = enabled;
        let plan = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "session"), true);
        let args = core_archive_recipe("out", &plan, Some("links.rs")).unwrap();
        let selected = |flag: &str| args.iter().any(|arg| arg.contains(flag));
        assert_eq!(selected("exact_header_default"), enabled);
        assert_eq!(selected("exact_bar_axis"), enabled);
        assert_eq!(selected("exact_bar_priority"), enabled);
        assert_eq!(selected("exact_bar_groups"), enabled);
        assert_eq!(selected("exact_bar_placement"), enabled);
        assert_eq!(selected("exact_back_display"), enabled);
        assert_eq!(selected("exact_bar_menus"), enabled);
        assert_eq!(selected("exact_leading_titles"), !enabled);
        assert_eq!(selected("exact_bar_customization"), enabled);
        assert_eq!(selected("exact_title_editor"), enabled);
        assert_eq!(selected("exact_title_segments"), enabled);
        assert_eq!(selected("exact_title_group"), enabled);
        assert_eq!(selected("exact_sheet_stops"), enabled);
        assert_eq!(selected("exact_shared_elements"), enabled);
    }
}

#[test]
fn only_a_field_with_a_list_links_suggestions() {
    let fixture = include_str!("../../tests/navigation/search_title.contract");
    let dir = tempfile::tempdir().unwrap();
    let date = include_str!("../../tests/date_suggestions.contract");
    let range = r#"component App:
  view:
    column:
      input type="range" list="marks" aria-label="Level"
      datalist id="marks":
        option value="0"
        option value="100"
"#;
    for (source, fields, dates, marks) in [
        (range.to_owned(), false, false, true),
        (range.replace(r#" list="marks""#, ""), false, false, false),
        (fixture.to_owned(), true, false, false),
        (fixture.replace(" list=\"cities\"", ""), false, false, false),
        (date.to_owned(), false, true, false),
        (
            date.replace(r#" list="days" -exact-list-only=limited"#, ""),
            false,
            false,
            false,
        ),
    ] {
        let enabled = fields || dates || marks;
        let app = contract::compile(&source).unwrap();
        crate::admit::admit_ios_plan(&app, dir.path(), false).unwrap();
        let session = crate::build::session_archive::SessionArchive::for_plan(&app, false, None);
        assert_eq!(session.is_some_and(|s| s.suggestions), enabled);
        let mut own = Selected::of(&BuildAction::LinkOwn(Own::Core));
        let mut sources = Vec::new();
        let hooks = swift_link::select_opt_in_hosts(
            &app,
            dir.path(),
            false,
            false,
            false,
            &mut sources,
            &own,
        )
        .unwrap();
        own.config.suggestions = hooks.suggestions;
        let plan = own.ios_plan(false, ("rust-native", "aarch64-apple-ios", "session"), true);
        let args = core_archive_recipe("out", &plan, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|a| a.contains("exact_suggestions")),
            enabled
        );
        for (file, linked) in [
            ("Suggestions.swift", enabled),
            ("FieldSuggestions.swift", fields),
            ("DateSuggestions.swift", dates),
            ("SliderMarks.swift", marks),
            ("SliderTicks.swift", marks),
        ] {
            assert_eq!(sources.iter().any(|p| p.ends_with(file)), linked, "{file}");
        }
    }
}

#[path = "control_metrics_tests.rs"]
mod control_metrics;

#[test]
fn standalone_wall_clock_selects_the_regional_settings_with_catalogs_or_a_read_of_them() {
    let hello = contract::compile_path(&root().join("apps/hello/app.contract")).unwrap();
    let viewport = contract::compile(
        r#"type Size = { width: number }
component App:
  resource size = exactViewport() as shape Size
  view:
    text size.width
"#,
    )
    .unwrap();
    let wall = contract::compile(
        r#"component App:
  resource wall = exactTime()
  view:
    text wall.epochAtZero
"#,
    )
    .unwrap();
    let place = contract::compile(
        r#"type Place = { timeZone: string, formatLocale: string }
component App:
  resource place = exactTime() as shape Place
  view:
    text place.timeZone
"#,
    )
    .unwrap();
    let hours = contract::compile(
        "component App:\n  resource clock = exactTime()\n  view:\n    text clock.formatLocale\n",
    )
    .unwrap();
    let time = contract::compile("component App:\n  view:\n    time datetime=0\n").unwrap();
    let interval =
        contract::compile("component App:\n  view:\n    progress start=0 end=1\n").unwrap();
    let catalog =
        contract::compile_path(&root().join("semantics/corpus/localized/texts.contract")).unwrap();
    for (app, selected, regional) in [
        (&hello, false, false),
        (&viewport, false, false),
        (&wall, true, false),
        (&time, true, false),
        (&interval, true, false),
        (&place, true, false),
        (&hours, true, true),
        (&catalog, true, true),
    ] {
        let ordinary = SessionArchive::for_plan(app, false, None);
        assert_eq!(ordinary.is_some(), selected);
        assert_eq!(ordinary.is_some_and(|archive| archive.wall_clock), selected);
        let own = registered_product(app, Own::Core, false, false);
        let shared = Selected::of(&BuildAction::Link);
        let host = canvas::Host::Standalone {
            declares_activities: false,
            ibex_carrier: false,
            app_code: false,
            app_direct: false,
            app_http: false,
            app_upload: false,
            app_download: false,
            app_secrets: false,
        };
        let drawing = canvas::Configuration::for_host(app, host);
        for (product, archives, worker, entry) in [
            (&own, (None, None), false, "exact_session_"),
            (&own, (None, None), true, "exact_worker_"),
            (&shared, (ordinary, None), false, "exact_session_"),
            (&shared, (None, Some(drawing)), false, "exact_session_"),
        ] {
            let (mut header, mut registry) = (String::new(), String::new());
            product.emit_wall_clock(archives, worker, &mut header, &mut registry);
            let symbol = format!("{entry}refresh_wall_clock");
            assert_eq!(header.contains(&symbol), selected);
            assert_eq!(registry.contains(&symbol), selected);
            assert_eq!(registry.contains("observeWallClock"), selected);
            assert_eq!(
                registry.contains("currentLocaleDidChangeNotification"),
                regional
            );
        }
        for piece in ["session", "inputs"] {
            let plan = own.ios_plan(false, ("rust", "aarch64-apple-ios", piece), false);
            let args = core_archive_recipe("out", &plan, Some("links.rs")).unwrap();
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_wall_clock")),
                selected
            );
            assert_eq!(
                args.iter().any(|arg| arg.contains("exact_localized")),
                regional
            );
            assert_eq!(plan.uses_no_std(), piece == "session");
        }
    }
}

#[test]
fn ios_products_link_control_measurements_and_markdown_runs_independently() {
    let hello = contract::compile_path(&root().join("apps/hello/app.contract")).unwrap();
    let app =
        |view: &str| contract::compile(&format!("component App:\n  view:\n    {view}\n")).unwrap();
    let select = app("select aria-label=\"Mood\":\n      option \"Calm\" value=\"c\"");
    let toggle = app(r#"input type="checkbox" switch aria-label="On""#);
    let list = app(
        "list listStyle=\"inset-grouped\":\n      section:\n        row:\n          text \"Map\"",
    );
    let markdown = app(r#"text "**bold**" markup="markdown""#);
    let card = contract::compile("component App:\n  state open = false\n  action go:\n    open = false\n  action changed(e: ToggleEvent):\n    open = e.newState == \"open\"\n  view:\n    scroll height=100:\n      row delete=go toggle=changed:\n        text \"Eggs\"\n").unwrap();
    let cases = [
        (
            app("label:\n      text \"Name\"\n      input"),
            "exact_control_label",
        ),
        (select, "exact_select_control"),
        (toggle, "exact_switch_control"),
        (list, "exact_grouped_rows"),
        (
            app(r#"list listStyle="inset-grouped":
      section:
        header:
          text "Language""#),
            "exact_grouped_labels",
        ),
        (markdown, "exact_apple_markdown"),
        (card, "exact_swipe_toggles"),
        (
            contract::compile("component App:\n  state held = true\n  action release:\n    held = false\n  view:\n    scroll height=80 scrolldragend=release\n").unwrap(),
            "exact_scroll_drags",
        ),
    ];
    let plain = native_archive_args(&hello, true);
    for (app, expected) in &cases {
        let args = native_archive_args(app, true);
        for &(_, flag) in &cases {
            assert_eq!(
                args.iter().any(|arg| arg.contains(flag)),
                flag == *expected,
                "{flag} in {args:?}"
            );
        }
        assert!(!plain.iter().any(|arg| arg.contains(expected)));
    }
    let dev = ios_dynamic_recipe(
        "out",
        "aarch64-apple-ios",
        ("rust-native", "inputs"),
        &Selected::of(&BuildAction::LinkOwn(Own::DynamicCore)),
    );
    assert!(dev.iter().any(|arg| arg.contains("exact_checkbox_control")));
    for (_, flag) in cases {
        assert!(
            dev.iter().any(|arg| arg.contains(flag)),
            "{flag} in {dev:?}"
        );
    }
}

#[test]
fn the_activity_bridge_needs_the_standard_library_even_without_a_resource() {
    let source = r#"type Started = { id: string }
type Fast = { left: number }
component App:
  mutation sent as shape Started
  action start:
    send sent = startActivity("fast", Fast(left=3))
  view:
    button "Start" press=start
"#;
    let plan = contract::compile(source).unwrap();
    let own = registered_product(&plan, Own::Core, false, false);
    let archive = own.ios_plan(false, ("rust", "aarch64-apple-ios", "session"), false);
    assert!(archive.uikit.activities);
    assert!(!archive.uses_no_std());
}

#[test]
fn an_app_with_a_library_needs_the_standard_library() {
    let plan = contract::compile("component App:\n  view:\n    text \"Hi\"\n").unwrap();
    let own = registered_product(&plan, Own::Core, false, false);
    let mut archive = own.ios_plan(false, ("rust", "aarch64-apple-ios", "session"), false);
    assert!(archive.uses_no_std());
    archive.app_code = true;
    assert!(!archive.uses_no_std());
}

#[test]
fn an_action_that_reads_an_optional_event_field_needs_the_standard_library() {
    for (read, optional) in [("e.offsetX > 1", false), ("e.isTrusted", true)] {
        let source = format!(
            "component App:\n  state seen = false\n  action go(e: MouseEvent):\n    seen = {read}\n  view:\n    column:\n      button \"Go\" press=go\n      text seen ? \"yes\" : \"no\"\n"
        );
        let plan = contract::compile(&source).unwrap();
        let mut own = registered_product(&plan, Own::Core, false, false);
        own.config.event_facts = plan.reads_event_facts();
        let archive = own.ios_plan(false, ("rust", "aarch64-apple-ios", "session"), false);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        let has = |flag: &str| args.iter().any(|a| a.contains(flag));
        assert_eq!(has("exact_event_facts"), optional, "{read}");
        // Without it, the record of a pointer press ends before the optional fields.
        assert_eq!(has(NO_STD), !optional, "{read}");
    }
}

#[test]
fn standalone_uikit_links_root_settings_only_for_kept_values() {
    let tables = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../semantics/corpus/localized/texts.contract");
    let size = |marker| {
        format!("component App\n  state size = 12{marker}\n  view\n    text `Size ${{size}}`\n")
    };
    let language = |step| {
        format!("component App\n  state n = 0\n  action go\n    {step}\n  view\n    button t(\"plain\") press=go\n")
    };
    for (source, expected) in [
        (size(" persist"), true),
        (
            size(" persist").replace("  view", "  action clear\n    forget size\n  view"),
            true,
        ),
        (size(" restore"), false),
        (size(""), false),
        (language("setLocale(\"fr\")"), true),
        (language("n = 1"), false),
    ] {
        let plan = contract::compile_path_source(&tables, &source).unwrap();
        let own = registered_product(&plan, Own::Core, false, false);
        let archive = own.ios_plan(false, ("rust", "aarch64-apple-ios", "session"), false);
        let args = core_archive_recipe("out", &archive, Some("links.rs")).unwrap();
        assert_eq!(
            args.iter().any(|a| a.contains("exact_root_settings")),
            expected
        );
        assert_eq!(
            args.iter().any(|a| a.contains("exact_forget")),
            source.contains("forget size")
        );
        let restore = plan.has_restoration_state();
        assert_eq!(
            args.iter().any(|a| a.contains("exact_restoration_state")),
            restore
        );
        assert_eq!(archive.uses_no_std(), !expected && !restore);
    }
}

#[test]
fn uikit_shares_saves_only_between_scenes_that_keep_values() {
    for (marker, step, expected) in [
        (" persist", "openWindow(\"/editor\")", true),
        (" persist", "nav = go(nav, \"/editor\")", false),
        ("", "openWindow(\"/editor\")", false),
    ] {
        let plan = contract::compile(&format!(
            "routes nav:\n  home \"/\":\n    editor \"/editor\"\ncomponent App:\n  state draft = \"\"{marker}\n  action edit:\n    {step}\n  view:\n    main navigationKey=`${{top(nav).id}}`:\n      text draft\n      button \"Edit\" press=edit\n"
        ))
        .unwrap();
        let args = native_archive_args(&plan, false);
        assert_eq!(
            args.iter().any(|a| a.contains("exact_shared_settings")),
            expected,
            "{marker:?} {step}"
        );
    }
    // The development host opens any plan.
    let dev = ios_dynamic_recipe(
        "out",
        "aarch64-apple-ios",
        ("rust-native", "inputs"),
        &Selected::of(&BuildAction::LinkOwn(Own::DynamicCore)),
    );
    assert!(dev.iter().any(|a| a.contains("exact_shared_settings")));
}

#[test]
fn text_controls_select_only_the_presenter_that_draws_the_words() {
    let button = r#"text "go" press=go role="button""#;
    let link = r#"text "go" href="https://example.com/""#;
    let linked = format!("text:\n        {link}");
    let paragraph = |run| format!("text:\n      {run}");
    let siblings = |first, second| format!("column:\n      {first}\n      {second}");
    let filled = "text \"code\" background-color=\"#eeeeee\"";
    for (body, inline, standalone) in [
        (button.to_owned(), false, true),
        (filled.to_owned(), false, false),
        (paragraph(filled), false, false),
        (link.to_owned(), false, true),
        (r#"text "Hello""#.to_owned(), false, false),
        (paragraph(r#"text "plain""#), false, false),
        (paragraph(link), true, false),
        (paragraph(button), true, false),
        (siblings("text:\n        text \"plain\"", link), false, true),
        (siblings(button, &linked), true, true),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  state count = 0\n  action go:\n    count = count + 1\n  view:\n    {body}\n"
        ))
        .unwrap();
        let hooks = swift_hooks::SwiftHooks::default();
        for reloadable in [false, true] {
            let reload = reloadable.then_some(&hooks);
            let mut sources = Vec::new();
            swift_link::text_sources(&mut sources, true, true, &plan, reload);
            let pills = body == paragraph(filled);
            for (name, expected) in [
                ("InlineControls.swift", inline),
                ("InlinePill.swift", pills),
                ("TextSelectionLayout.swift", inline || pills),
                ("TextControl.swift", standalone),
            ] {
                assert_eq!(
                    sources.iter().filter(|path| path.ends_with(name)).count(),
                    usize::from(expected || reloadable),
                    "{name} for {body}"
                );
            }
        }
    }
}

#[test]
fn a_language_links_its_reader_and_the_spoken_ranges() {
    let plain = "component App:\n  view:\n    column:\n      text \"Cat\"\n";
    for (source, linked) in [
        (plain.to_owned(), false),
        (plain.replace("\"Cat\"", "\"Cat\" lang=\"ja\""), true),
        (plain.replace("column", "column lang=\"ja\""), true),
    ] {
        let plan = contract::compile(&source).unwrap();
        assert_eq!(crate::selection::typography(&plan), linked, "{source}");
        assert_eq!(crate::selection::accessibility(&plan), linked, "{source}");
        assert_eq!(crate::selection::spoken_ranges(&plan), linked, "{source}");
        let mut sources = Vec::new();
        swift_link::text_sources(&mut sources, true, linked, &plan, None);
        for name in ["TextLanguage.swift", "LabelLanguage.swift"] {
            let count = sources.iter().filter(|path| path.ends_with(name)).count();
            assert_eq!(count, usize::from(linked), "{name} for {source}");
        }
        // Only a core of its own has the entries that the reader calls.
        let mut own = Selected::of(&BuildAction::Link);
        own.select_app_providers(&plan, &serde_json::Value::Null, true)
            .unwrap();
        assert_eq!(own.is_core(), linked, "{source}");
    }
}

#[test]
fn canvas_queries_use_the_drawers_archive() {
    let app = root().join("apps/caltrain");
    let manifest = contract::Manifest::read(&app).unwrap();
    let plan = contract::compile_path_ported_for_target(&app.join("app.contract"), "ios");
    let contract::PortCompiled::Ordinary(plan, _) = plan.unwrap() else {
        panic!("expected an ordinary plan");
    };
    let mut product = Selected::of(&BuildAction::Link);
    let data = tempfile::tempdir().unwrap();
    canvas::tests::write_query_crate(data.path());
    product.config.queries = queries::ios(data.path(), &manifest, &plan, false).unwrap();
    assert!(product.config.queries.is_some());
    product
        .configure_plan_providers(&plan, &manifest.json, (true, false, false))
        .unwrap();
    assert_eq!(product.own, None);
}

#[cfg(target_os = "macos")]
#[test]
fn looking_up_a_delivered_plan_leaves_the_bundle_unloaded() {
    let dir = tempfile::tempdir().unwrap();
    let program = dir.path().join("probe");
    let main = dir.path().join("main.swift");
    let links = dir.path().join("Links.swift");
    std::fs::write(&links, BUNDLED_PLAN).unwrap();
    let applier = dir.path().join("Applier.swift");
    let applier_source = std::fs::read_to_string(root().join("apple/swift/Applier.swift")).unwrap();
    let loader = applier_source
        .split_once("import UIKit")
        .unwrap()
        .1
        .split_once("func clampBaseline")
        .unwrap()
        .0;
    std::fs::write(&applier, format!("import Foundation\n{loader}")).unwrap();

    // Compile the product matcher without the unit-test cfg that also enables it.
    let lib = std::fs::read_to_string(root().join("apple/src/lib.rs")).unwrap();
    let matcher = lib
        .split_once("pub fn bundled_plan")
        .unwrap()
        .1
        .split_once("\n}")
        .unwrap()
        .0;
    let source = dir.path().join("bundle.rs");
    let object = dir.path().join("bundle.o");
    std::fs::write(
        &source,
        format!(
            r#"#![no_std]
use core::slice;
pub fn bundled_plan{matcher}
}}
#[no_mangle]
pub unsafe extern "C" fn borrows(p: *const u8, n: usize) -> bool {{
    bundled_plan(slice::from_raw_parts(p, n)).is_some()
}}
"#
        ),
    )
    .unwrap();
    assert!(std::process::Command::new("rustc")
        .args(["--edition=2021", "--crate-type=lib", "--emit=obj", "-O"])
        .args(["--cfg", "exact_core_product", "--cfg", "exact_core_no_std"])
        .args(["--cfg", "exact_bundled_plan"])
        .arg(source)
        .arg("-o")
        .arg(&object)
        .status()
        .unwrap()
        .success());
    std::fs::write(dir.path().join("hello.plan"), [42u8; 4096]).unwrap();
    std::fs::write(
        &main,
        r#"import Foundation
var count = -1
precondition(exactBundledPlan(&count) == nil && count == 0)
@_silgen_name("borrows") func borrows(_ bytes: UnsafeRawPointer, _ count: Int) -> Bool
let data = try loadBundledPlan()
let base = exactBundledPlan(&count)
precondition(count == 4096, "loader did not publish the bundle")
data.withUnsafeBytes {
  precondition($0.baseAddress == base)
  precondition(borrows($0.baseAddress!, $0.count), "product did not borrow the bundle")
  precondition(!borrows($0.baseAddress!, $0.count - 1))
}
try loadBundledPlan().withUnsafeBytes { precondition($0.baseAddress == base) }
"#,
    )
    .unwrap();
    assert!(std::process::Command::new("xcrun")
        .args(["--sdk", "macosx", "swiftc", "-target"])
        .arg(format!(
            "{}-apple-macos13.0",
            std::env::consts::ARCH.replace("aarch64", "arm64")
        ))
        .args([
            "-Osize",
            "-whole-module-optimization",
            "-Xfrontend",
            "-internalize-at-link"
        ])
        .arg(object)
        .arg(applier)
        .arg(links)
        .arg(main)
        .arg("-o")
        .arg(&program)
        .status()
        .unwrap()
        .success());
    assert!(std::process::Command::new(program)
        .status()
        .unwrap()
        .success());
}
