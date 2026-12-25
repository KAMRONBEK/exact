#[test]
fn seeded_release_pngs_keep_samples_and_never_grow() {
    use png::ColorType::{Grayscale, GrayscaleAlpha, Rgb, Rgba};
    let mut images = exact_linux_api::Images::default();
    for (w, h, color) in [
        (63, 31, Rgb),
        (63, 31, Rgba),
        (127, 47, Grayscale),
        (257, 257, Grayscale),
        (257, 257, GrayscaleAlpha),
        (257, 257, Rgb),
        (257, 257, Rgba),
    ] {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, w, h);
        encoder.set_color(color);
        encoder.set_compression(png::Compression::NoCompression);
        let mut writer = encoder.write_header().unwrap();
        let pixels = (0..(w * h) as usize * color.samples())
            .map(|i| i as u8)
            .collect::<Vec<_>>();
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
        for suffix in ["a", "b"] {
            images
                .files
                .insert(format!("assets/{w}-{color:?}-{suffix}.png"), bytes.clone());
        }
    }
    let source = images.files.clone();
    let photo = source.values().next().unwrap().clone();
    super::compact_pngs(&mut images);
    for (path, original) in source {
        let packed = &images.files[&path];
        assert!(packed.len() < original.len(), "{path}");
        let before = exact_linux_api::png(&original).unwrap();
        let after = exact_linux_api::png(packed).unwrap();
        assert_eq!((after.width, after.height), (before.width, before.height));
        assert_eq!(after.rgba, before.rgba);
    }
    images.files.insert("assets/sample.jpg".into(), photo);
    let packed = images.files.clone();
    super::compact_pngs(&mut images);
    assert_eq!(images.files, packed);

    // Expanding these one-bit samples to bytes would grow the file.
    let mut tiny = Vec::new();
    let mut encoder = png::Encoder::new(&mut tiny, 256, 8);
    encoder.set_depth(png::BitDepth::One);
    encoder.set_filter(png::Filter::NoFilter);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&(0..=255).collect::<Vec<u8>>())
        .unwrap();
    writer.finish().unwrap();
    images.files.insert("assets/gray.png".into(), tiny.clone());
    super::compact_pngs(&mut images);
    assert_eq!(images.files["assets/gray.png"], tiny);

    let mut tagged = Vec::new();
    let mut encoder = png::Encoder::new(&mut tagged, 63, 31);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_compression(png::Compression::NoCompression);
    encoder.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[117; 63 * 31 * 3]).unwrap();
    writer.finish().unwrap();
    images
        .files
        .insert("assets/tagged.png".into(), tagged.clone());
    super::compact_pngs(&mut images);
    assert_eq!(images.files["assets/tagged.png"], tagged);

    let cut = images.files.values_mut().next().unwrap();
    cut.truncate(cut.len() - 12);
    assert!(super::refilter_png(cut).is_none());
    let damaged = images.files.clone();
    super::compact_pngs(&mut images);
    assert_eq!(images.files, damaged);
}

#[test]
fn seeded_release_pngs_shrink_a_balanced_gradient() {
    for side in [256, 1024] {
        let mut input = Vec::new();
        let mut encoder = png::Encoder::new(&mut input, side, side);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_compression(png::Compression::Balanced);
        encoder.set_filter(png::Filter::Sub);
        let mut writer = encoder.write_header().unwrap();
        let scale = side - 1;
        let pixels: Vec<_> = (0..side)
            .flat_map(|y| {
                (0..side).flat_map(move |x| {
                    [
                        (x * 255 / scale) as u8,
                        (y * 255 / scale) as u8,
                        (x * y * 255 / (scale * scale)) as u8,
                    ]
                })
            })
            .collect();
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
        let packed = super::refilter_png(&input).expect("the gradient should shrink");
        assert!(packed.len() < input.len());
        assert!(
            packed.len() <= 28 * 1024,
            "{} bytes for {side} square",
            packed.len()
        );
        assert_eq!(
            exact_linux_api::png(&packed).unwrap().rgba,
            exact_linux_api::png(&input).unwrap().rgba
        );
    }
}

#[test]
fn presenter_verification_and_handoff_keep_their_scopes() {
    use exact_linux_api::{MotionWindow as Window, Provider::*, World as Scene};
    let handoff = [
        DrawingActivities,
        World(Scene::ChronoBounce),
        World(Scene::VectorSwarm),
        World(Scene::PlantLife),
        Regions,
        Script,
        MotionWindow(Window::Script),
        Facts,
        TimedFacts,
        TimedCommands,
        Queries,
        Activities,
        ActivityQueries,
        TimedQueries,
    ];
    let verify_only = [
        AccountScript,
        OriginScript,
        Account,
        Providers,
        Documents,
        MotionWindow(Window::Documents),
    ];
    let ordinary = [
        Plain,
        Live,
        Transfer,
        Commands,
        Origin,
        Motion,
        Local,
        Reads,
        Sends,
        LocalCommands,
        ReadsCommands,
        SendsCommands,
        MotionWindow(Window::Commands),
        MotionWindow(Window::Local),
        MotionWindow(Window::Reads),
        MotionWindow(Window::Sends),
    ];
    for provider in handoff.into_iter().chain(verify_only).chain(ordinary) {
        assert_eq!(
            super::can_prelaunch(provider),
            handoff.contains(&provider),
            "{provider:?}"
        );
        let verify = handoff.contains(&provider) || verify_only.contains(&provider);
        assert_eq!(
            super::needs_verification(provider, false),
            verify,
            "{provider:?}"
        );
        assert_eq!(
            super::needs_verification(provider, true),
            verify || provider == Origin,
            "{provider:?} with routes"
        );
    }
}

#[test]
fn seeded_dev_closes_a_window_that_saves_before_it_opens_the_next() {
    use crate::ops::stage::Product as _;
    for keeps in [false, true] {
        let product = super::Product {
            dir: tempfile::tempdir().unwrap(),
            package: None,
            provider: exact_linux_api::Provider::Script,
            keeps,
        };
        assert_eq!(product.overlaps(), !keeps);
    }
}

#[test]
fn seeded_local_notebook_uses_checked_typescript_imports() {
    notebook_script("fixtures/local", "exact-linux-origin-script");
}

#[test]
fn seeded_account_notes_uses_checked_typescript_imports() {
    notebook_script("release", "exact-linux-account-script");
}

fn notebook_script(path: &str, runner: &str) {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let fixture = super::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../apps/notes")
        .join(path);
    fs::copy(fixture.join("app.json"), root.join("app.json")).unwrap();
    let source = fs::read_to_string(fixture.join("app.contract")).unwrap();
    let source = source
        .replace(
            "  resource wall",
            "  resource summary = heading(draft) as shape string else empty()\n  resource wall",
        )
        .replace("    column gap=8:", "    column gap=8:\n      text summary");
    fs::write(root.join("app.contract"), &source).unwrap();
    fs::write(
        root.join("app.ts"),
        r#"import type { TypeScriptSources } from "./app.contract";
import { preview } from "./preview";
export const heading: TypeScriptSources["heading"] = preview;"#,
    )
    .unwrap();
    let build = || super::compile(root, false, None);
    let module = root.join("preview.ts");
    let preview = "export const preview = (s: string) => s.trim();";
    fs::write(&module, preview).unwrap();
    if exact_js_ts_build::Tools::resolve().is_err() {
        assert!(build().err().unwrap().contains("EXACT_TS_TOOLS_DIR"));
        return;
    }
    let extra = root.join("app.ibc");
    fs::write(&extra, "extra bytecode").unwrap();
    assert!(build().err().unwrap().contains("bytecode"));
    fs::remove_file(extra).unwrap();
    let (app, plan, _) = build().unwrap();
    let presenter = app.provider(&plan);
    assert_eq!(presenter.runner(), runner);
    assert!(super::needs_verification(presenter, false));
    assert!(!super::can_prelaunch(presenter));
    fs::write(
        &module,
        "export const preview = (s: string): string => s.length;",
    )
    .unwrap();
    assert!(build().err().unwrap().contains("app.ts"));
    fs::write(&module, preview).unwrap();
    let manifest = root.join("app.json");
    let mut json: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    json["packages"] = serde_json::json!(["@exact/notifications"]);
    json["grants"] = serde_json::json!(["notifications.deliver"]);
    fs::write(manifest, json.to_string()).unwrap();
    let body = source
        .replace(
            "  action add:",
            r#"  action remind:
    post(id="one", title=summary, tapUrl="/")
  action add:"#,
        )
        .replace(
            "      text summary",
            r#"      button "Remind" press=remind"#,
        );
    fs::write(
        root.join("app.contract"),
        format!("use scheduleLocal as post from \"@exact/notifications\"\n{body}"),
    )
    .unwrap();
    if path == "fixtures/local" {
        let (linked, plan, _) = build().unwrap();
        assert_eq!(linked.provider(&plan), super::api::Provider::Providers);
        assert!(super::debian_dependencies(&linked, &plan, false)
            .contains("xdg-desktop-portal (>= 1.20)"));
        let bytes = super::api::encode(&linked, &plan).unwrap();
        use sha2::{Digest, Sha256};
        let decode = super::api::providers::decode;
        assert!(decode(&bytes, [0; 32]).is_err());
        let (_, decoded) = decode(&bytes, Sha256::digest(&bytes).into()).unwrap();
        assert_eq!(decoded, plan);
    } else {
        let reason = build().err().unwrap();
        assert!(
            reason.contains("scheduleLocal") && reason.contains("account partition"),
            "{reason}"
        );
    }
}

const COLLECTION_REMINDER: &str = r#"use scheduleLocal as post from "@exact/notifications"
routes nav:
  home "/":
    note "/notes/:id"
type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component Notes:
  action remind:
    post(id="one", title="Review", tapUrl=path("note", "42"))
  action follow(url: string):
    nav = go(nav, url)
  view:
    column navigationKey=`${top(nav).id}` navigate=follow:
      button "Remind" press=remind
      list virtualized=true height=200 estimated-item-height=48:
        for n in notes:
          row height=48:
            text n.title
"#;

fn reminder_app() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let manifest = serde_json::json!({
        "app":{"id":"org.example.notes","name":"Notes"},
        "packages":["@exact/notifications"],
        "grants":["notifications.deliver","clipboard.write"]
    });
    std::fs::write(root.join("app.json"), manifest.to_string()).unwrap();
    dir
}

fn collection_reminder(source: &str) -> Result<super::api::Provider, String> {
    let dir = reminder_app();
    let root = dir.path();
    std::fs::write(root.join("app.contract"), source).unwrap();
    let (app, plan, _) = super::compile(root, false, None)?;
    Ok(app.provider(&plan))
}

#[test]
fn seeded_collection_reminder_can_handle_external_navigation() {
    assert_eq!(
        collection_reminder(COLLECTION_REMINDER).unwrap(),
        super::api::Provider::Providers
    );
    let untargeted = COLLECTION_REMINDER.replace(", tapUrl=path(\"note\", \"42\")", "");
    let reason = collection_reminder(&untargeted).unwrap_err();
    assert!(reason.contains("Navigate"), "{reason}");
}

#[test]
fn seeded_collection_reminder_checks_menus_and_shortcuts() {
    for (control, diagnostic) in [
        (
            r#"button "Options" popovertarget="menu"
      column id="menu" popover="auto" role="menu" position="absolute":
        button "Remind" role="menuitem" press=remind"#,
            "popover",
        ),
        (r#"text "Notes" aria-keyshortcuts="Escape""#, "shortcut"),
    ] {
        let source = COLLECTION_REMINDER.replace(
            "list virtualized",
            &format!("{control}\n      list virtualized"),
        );
        let reason = collection_reminder(&source).unwrap_err();
        assert!(reason.contains(diagnostic), "{reason}");
    }
}

#[test]
fn seeded_linux_reminder_presenters_match_the_sdk() {
    use std::fs;
    for (collection, script, lock) in [
        (false, false, "Provider.lock"),
        (true, false, "origin-Provider.lock"),
        (false, true, "script-Provider.lock"),
        (true, true, "script-origin-Provider.lock"),
    ] {
        let dir = reminder_app();
        let root = dir.path();
        let mut source = COLLECTION_REMINDER.to_owned();
        if !collection {
            source.truncate(source.find("      list virtualized").unwrap());
            source.replace_range(
                source.find("type Note").unwrap()..source.find("component Notes").unwrap(),
                "",
            );
        }
        if script {
            fs::write(
                root.join("app.ts"),
                "export const heading = (s: string) => s.trim();",
            )
            .unwrap();
            source = source
                .replace(
                    "  action remind:",
                    "  resource summary = heading(\"42\") as shape string else empty()\n  action remind:",
                )
                .replace("title=\"Review\"", "title=summary");
        }
        let build = |body: &str| {
            fs::write(root.join("app.contract"), body).unwrap();
            super::compile(root, false, None)
        };
        let row = super::api::providers::ReminderLinks::select(collection, script);
        assert_eq!(row.lock, lock);
        assert_eq!(row.features.contains(&"origin"), collection);
        assert_eq!(row.features.contains(&"script"), script);
        assert!(!row.commands());
        let accepted = build(&source);
        if script && exact_js_ts_build::Tools::resolve().is_err() {
            assert!(accepted.err().unwrap().contains("EXACT_TS_TOOLS_DIR"));
        } else {
            let (app, plan, _) = accepted.unwrap();
            let linked = super::api::providers::ReminderLinks::for_app(&app, &plan).unwrap();
            assert_eq!(linked.lock, lock);
        }
        let page = "type Page = { hasFocus: bool }\ncomponent Notes:\n  resource page = exactPage() as shape Page";
        let network = "source fetch() -> number:\n  url \"https://example.org/count\"\ncomponent Notes:\n  resource count = fetch() as shape number";
        for (part, variant) in [
            (
                "commands",
                source.replace("press=remind", "press=remind title=\"Post\""),
            ),
            (
                "copyText",
                source.replace("  action remind:", "  action remind:\n    copyText(\"42\")"),
            ),
            ("exactPage", source.replace("component Notes:", page)),
            ("network", source.replace("component Notes:", network)),
        ] {
            let reason = build(&variant)
                .err()
                .expect("unsupported reminder combination");
            assert!(
                reason.contains("scheduleLocal")
                    && reason.contains(part)
                    && reason.contains("omit"),
                "{lock} with {part} gave {reason:?}"
            );
        }
    }
}
