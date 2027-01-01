mod actor;
mod notebook;
mod ranges;
mod refresh;
mod reminders;
mod sounds;
mod videos;

use super::Path;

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
    use exact_linux_api::{DataWindow, MotionWindow as Window, Provider::*, World as Scene};
    let handoff = [
        DrawingActivities,
        World(Scene::ChronoBounce),
        World(Scene::VectorSwarm),
        World(Scene::PlantLife),
        World(Scene::AnimatedPreview),
        Regions,
        Script,
        MotionWindow(Window::Script),
        ScriptHttp,
        ScriptActor,
        AppCode,
        AppCodeHttp,
        ScriptAppCode,
        ScriptAppCodeHttp,
        MotionWindow(Window::ScriptHttp),
        DataTransfer(DataWindow::Script),
        DataTransfer(DataWindow::ScriptHttp),
        Facts,
        TimedFacts,
        TimedCommands,
        QueryCommands,
        Queries,
        Activities,
        ActivityQueries,
        TimedQueries,
    ];
    let verify_only = [
        AccountScript,
        OriginScript,
        OriginScriptHttp,
        OriginScriptActor,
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
fn a_kept_row_requires_presenter_verification() {
    for (attribute, verify) in [("", false), ("keep-mounted=[4]", true)] {
        let source = format!(
            "component App:\n  view:\n    list virtualized=true height=90 {attribute}:\n      for i in range(9) key=i:\n        text `Row ${{i}}` height=20\n"
        );
        let plan = contract::compile(&source).unwrap();
        assert_eq!(super::plan_needs_verification(&plan), verify, "{attribute}");
    }
}

#[test]
fn a_key_listener_or_tab_stop_requires_presenter_verification() {
    let source = r#"component App:
  state last = ""
  action key(k: string):
    last = k
  view:
    column keydown=key:
      text last
"#;
    let verified = |attribute| {
        let plan = contract::compile(&source.replace("keydown=key", attribute)).unwrap();
        super::plan_needs_verification(&plan)
    };
    assert!(!verified(""));
    assert!(verified("keydown=key"));
    assert!(verified("keyup=key"));
    assert!(verified("keycapture=key"));
    assert!(verified("tabindex=0"));
}

#[test]
fn an_action_that_awaits_a_motion_requires_presenter_verification() {
    let verified = |then| {
        let plan = contract::compile(&format!(
            "component App:\n  state away = false\n  state ended = 0\n  action count:\n    ended = ended + 1\n  action go:\n    away = true\n{then}  view:\n    column id=\"card\" opacity=(away ? 0 : 1) transition=\"opacity 1s\":\n      button \"Go\" press=go\n      text `${{ended}}`\n"
        ))
        .unwrap();
        super::plan_needs_verification(&plan)
    };
    assert!(!verified(""));
    assert!(verified("    motion(\"card\", then=count)\n"));
}

/// An installed presenter can be older than the CLI, with the same protocol.
#[test]
fn seeded_a_read_with_a_header_asks_the_presenter_whether_it_can_open_the_app() {
    let verified = |header: &str| {
        let plan = contract::compile(&format!(
            "source count() -> number:\n  url \"http://127.0.0.1:1/count\"\n{header}component App:\n  resource n = count() as shape number\n  view:\n    text n.toString()\n"
        ))
        .unwrap();
        super::plan_needs_verification(&plan)
    };
    assert!(!verified(""));
    for name in ["X-Exact-Loopback-Client", "X-Key"] {
        assert!(verified(&format!("  header \"{name}\" \"mail-reader\"\n")));
    }
}

#[test]
fn seeded_dev_closes_a_window_that_saves_before_it_opens_the_next() {
    use crate::ops::stage::Product as _;
    for keeps in [false, true] {
        let product = super::Product {
            read: Default::default(),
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
    notebook::script("fixtures/local", "exact-linux-origin-script");
}

#[test]
fn seeded_account_notes_uses_checked_typescript_imports() {
    notebook::script("release", "exact-linux-account-script");
}

#[test]
fn seeded_a_package_that_sends_from_typescript_needs_certificates() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let write = |name, text| std::fs::write(dir.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.sends","name":"Sends"}}"#,
    );
    write(
        "app.contract",
        "component App:\n  mutation reply as shape string\n  action go:\n    send reply = ask()\n  view:\n    button \"Ask\" press=go\n",
    );
    for (code, sends) in [
        ("export const ask = (): string => \"\";", false),
        (
            "import { fetch } from \"exact:http\";\nexport const grants = \"net.fetch https://a.test\";\nexport const ask = (): string => String(fetch(\"https://a.test/\", {}).status);",
            true,
        ),
    ] {
        write("app.ts", code);
        let (app, plan, _) = super::compile(dir.path(), false, None).unwrap();
        assert_eq!(app.provider(&plan).app_http(), sends);
        let depends = super::debian_dependencies(&app, &plan, false);
        assert_eq!(depends.contains("ca-certificates"), sends, "{depends}");
    }
}

#[test]
fn seeded_app_ts_calls_the_modules_of_a_linux_app() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("modules/meter/linux")).unwrap();
    let write = |name, text: &str| std::fs::write(root.join(name), text).unwrap();
    let app = "component App:\n  mutation read as shape string\n  action go:\n    send read = label(\"a\")\n  view:\n    button \"Read\" press=go\n";
    let manifest =
        r#"{"app":{"id":"org.example.meter","name":"Meter"},"packages":["local/meter"]}"#;
    write("app.json", manifest);
    write("app.contract", app);
    write("modules/meter/linux/lib.rs", "// The build compiles it.");
    let module = "type Reading = { name: string, count: number }\nmodule:\n  async read(name: string) -> Reading\n";
    write("modules/meter/module.contract", module);
    let calls = r#"import { read } from "local/meter";
export async function label(name: string): Promise<string> { return (await read({ name })).name; }"#;
    write("app.ts", calls);
    let build = || super::compile(root, false, None);
    let (app, plan, _) = build().unwrap();
    assert_eq!(app.provider(&plan), super::api::Provider::Providers);
    let bytes = super::api::encode(&app, &plan).unwrap();
    let digest = <sha2::Sha256 as sha2::Digest>::digest(&bytes).into();
    let (opened, _) = super::api::providers::decode(&bytes, digest).unwrap();
    let Some(super::api::Payload::Providers(data)) = opened.payload else {
        panic!("expected linked modules")
    };
    assert!(data.module.is_some() && data.collection.is_none());

    // The build names what cannot be beside a module.
    let refused = |reason: &str| {
        let error = build().err().expect(reason);
        assert!(error.contains(reason), "{error}");
    };
    write("app.ts", &calls.replace("read({", "erase({"));
    refused("erase");
    let sends = format!("import {{ fetch }} from \"exact:http\";\nexport const grants = \"net.fetch https://a.test\";\n{calls}")
        .replace(").name;", ").name + fetch(\"https://a.test\");");
    write("app.ts", &sends);
    refused("native modules");
}

#[test]
fn a_link_drags_only_the_app_files_that_app_ts_can_read() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
    let build = || super::compile(dir.path(), false, None);
    write(
        "app.json",
        r#"{"app":{"id":"org.example.mail","name":"Mail"}}"#,
    );
    let source = r#"component App:
  state saved = "a.pdf"
  mutation reply as shape string
  action go:
    send reply = save()
  view:
    column:
      button "Save" press=go
      link href="/" draggable=true dataTransfer=DataTransfer(files=["app:/data/mail/a.pdf"], names=["Report.pdf"]):
        text "Report"
"#;
    let bare = source
        .replace("  mutation reply as shape string\n", "")
        .replace("    send reply = save()", "    saved = \"b.pdf\"");
    write("app.contract", &bare);
    let error = build().err().unwrap();
    assert!(
        error.contains("app:/data/mail/a.pdf") && error.contains("exact:http"),
        "{error}"
    );
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let script = |grant: &str| {
        write(
            "app.ts",
            &format!(
                r#"import {{ fetch }} from "exact:http";
export const grants = `net.fetch https://a.test{grant}`;
export const save = (): string => String(fetch("https://a.test/", {{}}).status);"#
            ),
        );
    };
    let computed = source.replace(r#""app:/data/mail/a.pdf""#, "`app:/data/mail/${saved}`");
    let anywhere = source.replace(r#""app:/data/mail/a.pdf""#, "`app:${saved}`");
    let unknown = source.replace(r#""app:/data/mail/a.pdf""#, "saved");
    for (source, grant, granted) in [
        (source, "", false),
        (source, "\nfs.read app:/data/other", false),
        (source, "\nfs.read app:/data/mail", true),
        (&computed, "", false),
        (&computed, "\nfs.read app:/data/other", false),
        (&computed, "\nfs.read app:/data/mail", true),
        (&computed, "\nfs.read app:/data/mail/2026", true),
        (&anywhere, "\nfs.read app:/tmp", false),
        (&anywhere, "\nfs.read app:/data/mail", true),
        // The window names the path when a drag starts without its grant.
        (&unknown, "", true),
    ] {
        write("app.contract", source);
        script(grant);
        match build() {
            Ok((app, plan, _)) => {
                assert!(granted, "{grant}");
                assert_eq!(
                    app.provider(&plan).runner(),
                    "exact-linux-script-http-transfer"
                );
                assert_eq!(app.drag_reads, grant.trim());
            }
            Err(error) => {
                assert!(!granted, "{grant}: {error}");
                assert!(error.contains("`fs.read app:/data`"), "{error}");
            }
        }
    }
}

#[test]
fn a_presenter_opens_only_whole_drag_lines_that_it_can_use() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let write = |name, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
    write(
        "app.json",
        r#"{"app":{"id":"org.example.mail","name":"Mail"}}"#,
    );
    let source = r#"component App:
  state saved = "a.pdf"
  mutation reply as shape string
  action go:
    send reply = save()
  view:
    column:
      button "Save" press=go
      link href="/" draggable=true dataTransfer=DataTransfer(files=["app:/data/mail/a.pdf"], names=["Report.pdf"]):
        text "Report"
"#;
    let http = r#"import { fetch } from "exact:http";
export const grants = `net.fetch https://a.test
fs.read app:/data/mail`;
export const save = (): string => String(fetch("https://a.test/", {}).status);"#;
    let card = source.replace(
        r#"files=["app:/data/mail/a.pdf"], names=["Report.pdf"]"#,
        r#"text="Report""#,
    );
    let plain = r#"export const save = (): string => "a.pdf";"#;
    for (source, script, runner, valid) in [
        (source, http, "exact-linux-script-http-transfer", true),
        (&card, http, "exact-linux-script-http-transfer", false),
        (&card, plain, "exact-linux-script-transfer", false),
    ] {
        write("app.contract", source);
        write("app.ts", script);
        let (mut app, plan, _) = super::compile(dir.path(), false, None).unwrap();
        assert_eq!(app.provider(&plan).runner(), runner);
        open(&app, &plan, dir.path()).unwrap();
        for (line, whole) in [
            ("fs.read app:/data/mail", true),
            ("fs.read", false),
            ("fs.write app:/data/mail", false),
        ] {
            app.drag_reads = line.into();
            let opened = open(&app, &plan, dir.path());
            assert_eq!(
                opened.is_ok(),
                valid && whole,
                "{runner} {line}: {opened:?}"
            );
        }
    }
}

#[test]
fn a_desktop_build_gives_its_package_the_declared_streams() {
    let dir = tempfile::tempdir().unwrap();
    let source = r#"source edits() -> string:
  url "https://example.test/edits"
  header "X-Token" "one"
component App:
  state last = ""
  resource event = edits() as shape string else empty()
  action record:
    last = event
  view:
    text last
"#;
    std::fs::write(dir.path().join("app.contract"), source).unwrap();
    let write = |streams: &str| {
        let manifest = format!(r#"{{"app":{{"id":"org.example.feed","name":"Feed"}}{streams}}}"#);
        std::fs::write(dir.path().join("app.json"), manifest).unwrap();
    };
    write(r#","event_streams":{"event":{"on_event":"record","reconnect":true}}"#);
    let (app, plan, _) = super::compile(dir.path(), false, None).unwrap();
    assert_eq!(app.streams, "event record - - 60000 1 0");
    assert!(super::debian_dependencies(&app, &plan, false).contains("ca-certificates"));
    let parts = super::parts(&app, &plan);
    assert_eq!(parts, [(super::api::STREAMS, super::api::STREAMS_REPAIR)]);
    let package = super::super::windows::compile(dir.path(), false).unwrap();
    assert_eq!(package.app.streams, app.streams);
    assert_eq!(package.runner, exact_windows_api::Runner::Streams);
    // `exact build` refuses a limit out of range.
    write(r#","event_streams":{"event":{"on_event":"record","idle_ms":1}}"#);
    let refused = super::compile(dir.path(), false, None).err().unwrap();
    assert!(refused.contains("event/idle_ms"), "{refused}");
    // Without the declaration the source answers once, and its header leaves with the read.
    write("");
    let (app, ..) = super::compile(dir.path(), false, None).unwrap();
    assert_eq!(app.streams, "");
}

/// app.ts reads a stream through the declared source, and sends its other requests itself.
#[test]
fn a_script_app_reads_only_the_streams_that_it_declares() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, text: &str| std::fs::write(dir.path().join(name), text).unwrap();
    let source = r#"source edits() -> string:
  url "https://example.test/edits"
  header "X-Token" "one"
component App:
  mutation told as shape string
  resource event = edits() as shape string else empty()
  action record:
    send told = loud(event)
  view:
    text told ?? ""
"#;
    write("app.contract", source);
    write(
        "app.ts",
        "export const loud = (s: string): string => s.toUpperCase();",
    );
    let manifest = |streams: &str| {
        let app = format!(r#"{{"app":{{"id":"org.example.feed","name":"Feed"}}{streams}}}"#);
        write("app.json", &app);
    };
    manifest(r#","event_streams":{"event":{"on_event":"record"}}"#);
    let (app, plan, _) = super::compile(dir.path(), false, None).unwrap();
    assert_eq!(app.provider(&plan).runner(), "exact-linux-script");
    assert_eq!(app.streams, "event record - - 60000 0 0");
    let parts = super::parts(&app, &plan);
    assert_eq!(parts, [(super::api::STREAMS, super::api::STREAMS_REPAIR)]);
    open(&app, &plan, dir.path()).unwrap();
    manifest("");
    let refused = super::compile(dir.path(), false, None).err().unwrap();
    assert!(refused.contains("app.ts"), "{refused}");
}

/// An account fills the secret of a stream, and sends it only to its own provider.
#[test]
fn an_account_app_streams_with_its_own_credential() {
    let dir = tempfile::tempdir().unwrap();
    let notes = Path::new(env!("CARGO_MANIFEST_DIR")).join("../apps/notes/release");
    let read = |name: &str| std::fs::read_to_string(notes.join(name)).unwrap();
    let mut manifest: serde_json::Value = serde_json::from_str(&read("app.json")).unwrap();
    manifest["event_streams"] = serde_json::json!({ "event": { "on_event": "record" } });
    std::fs::write(dir.path().join("app.json"), manifest.to_string()).unwrap();
    let build = |url: &str, secret: &str| {
        let source = format!("source edits() -> Profile:\n  url \"{url}\"\n  header \"Authorization\" \"Bearer {{secret:{secret}}}\"\n\ncollection notes");
        let event = "  resource event = edits() when account.state == \"signed-in\" as shape Profile else empty(subject=\"\")\n  resource wall";
        let record = "  action record:\n    draftText = event.subject\n  action typeDraft";
        let source = read("app.contract")
            .replacen("collection notes", &source, 1)
            .replacen("  resource wall", event, 1)
            .replacen("  action typeDraft", record, 1);
        std::fs::write(dir.path().join("app.contract"), source).unwrap();
        super::compile(dir.path(), false, None)
    };
    let own = "http://127.0.0.1:8787/edits";
    let (app, plan, _) = build(own, "auth.access_token").unwrap();
    assert_eq!(app.streams, "event record - - 60000 0 0");
    let parts = super::parts(&app, &plan);
    assert_eq!(parts, [(super::api::STREAMS, super::api::STREAMS_REPAIR)]);
    open(&app, &plan, dir.path()).unwrap();
    for (url, secret) in [
        ("https://other.example/edits", "auth.access_token"),
        (own, "other"),
    ] {
        let refused = build(url, secret).err().unwrap();
        assert!(refused.contains("auth.secret"), "{refused}");
    }
    let copies = std::fs::read_to_string(dir.path().join("app.contract")).unwrap();
    let copies = copies
        .replacen("{secret:other}", "{secret:auth.access_token}", 1)
        .replacen("  action add:\n", "  action add:\n    copyText(draft)\n", 1);
    manifest["grants"] = serde_json::json!(["clipboard.write"]);
    std::fs::write(dir.path().join("app.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.path().join("app.contract"), copies).unwrap();
    let (app, plan, _) = super::compile(dir.path(), false, None).unwrap();
    assert_eq!(app.provider(&plan), super::api::Provider::Providers);
    assert_eq!(app.streams, "event record - - 60000 0 0");
    open(&app, &plan, dir.path()).unwrap();

    manifest["grants"] = serde_json::json!(["net.websocket wss://notes.example"]);
    std::fs::write(dir.path().join("app.json"), manifest.to_string()).unwrap();
    let refused = build("wss://notes.example/edits", "auth.access_token")
        .err()
        .unwrap();
    assert!(
        refused.contains("`event`") && refused.contains("WebSocket") && refused.contains("HTTP"),
        "{refused}"
    );
}

#[test]
fn a_desktop_build_of_a_websocket_needs_the_programs_that_open_one() {
    let dir = tempfile::tempdir().unwrap();
    let write = |origin: &str| {
        let source = format!(
            r#"source feed() -> string:
  url "{origin}/feed"
  header "X-Token" "one"
source say(text: string) -> bool:
  socket feed
  body json
component App:
  mutation said as shape bool
  resource last = feed() as shape string?
  action record:
    send said = say("more")
  view:
    text last ?? ""
"#
        );
        std::fs::write(dir.path().join("app.contract"), source).unwrap();
        let manifest = format!(
            r#"{{"app":{{"id":"org.example.feed","name":"Feed"}},"grants":["net.websocket {origin}"],"event_streams":{{"last":{{"on_event":"record"}}}}}}"#
        );
        std::fs::write(dir.path().join("app.json"), manifest).unwrap();
    };
    let linux = |dev| super::compile(dir.path(), dev, None);
    let windows = |dev| super::super::windows::compile(dir.path(), dev);
    write("wss://example.test");
    let (app, plan, _) = linux(false).unwrap();
    assert_eq!(app.streams, "last record - - 60000 0 socket");
    assert!(super::debian_dependencies(&app, &plan, false).contains("ca-certificates"));
    // A message is no submission, whose outcome a window keeps.
    assert_eq!(app.provider(&plan), super::api::Provider::Reads);
    let streams = (super::api::STREAMS, super::api::STREAMS_REPAIR);
    let sockets = (super::api::SOCKETS, super::api::SOCKETS_REPAIR);
    assert_eq!(super::parts(&app, &plan), [streams, sockets]);
    let package = windows(false).unwrap();
    assert_eq!(package.runner, exact_windows_api::Runner::Sockets);
    // Only a development build opens `ws:`, at a numeric address.
    write("ws://127.0.0.1:8080");
    let (app, plan, _) = linux(true).unwrap();
    assert!(!super::debian_dependencies(&app, &plan, false).contains("ca-certificates"));
    assert!(windows(true).is_ok());
    let refusals = [linux(false).err(), windows(false).err()];
    for refused in refusals.map(Option::unwrap) {
        assert!(refused.contains("needs wss://"), "{refused}");
    }
    write("ws://localhost:8080");
    let refusals = [linux(true).err(), windows(true).err()];
    let refusals = refusals.map(Option::unwrap);
    assert!(
        refusals.iter().all(|why| why.contains("numeric loopback")
            && why.contains("ws://")
            && why.contains("wss://")),
        "{refusals:?}"
    );
}

#[test]
fn seeded_a_package_with_an_iframe_installs_its_library() {
    let dir = tempfile::tempdir().unwrap();
    for (view, page) in [
        (r#"text "Hello""#, false),
        (r#"iframe "data:text/html,Hello" sandbox="""#, true),
    ] {
        let source = format!("component App:\n  view:\n    column:\n      {view}\n");
        std::fs::write(dir.path().join("app.contract"), source).unwrap();
        let (app, plan, _) = super::compile(dir.path(), false, None).unwrap();
        let depends = super::debian_dependencies(&app, &plan, false);
        for package in ["libwebkitgtk-6.0-4", "bubblewrap", "xdg-dbus-proxy"] {
            assert_eq!(depends.contains(package), page, "{depends}");
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn seeded_a_package_holds_the_files_of_its_fonts() {
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};
    let folder = tempfile::tempdir().unwrap();
    let [root, made, open] = ["app", "made", "open"].map(|name| folder.path().join(name));
    let font = include_bytes!("../../../../layout/corpus/data/flow-square.ttf");
    let file = "assets/fonts/Square.ttf";
    fs::create_dir_all(root.join("assets/fonts")).unwrap();
    fs::create_dir(&made).unwrap();
    fs::write(root.join(file), font).unwrap();
    let manifest = r#"{"app":{"id":"org.example.board","name":"Board"}}"#;
    fs::write(root.join("app.json"), manifest).unwrap();
    let source = format!(
        "font \"Board\" = \"{file}\"\ncomponent App:\n  view:\n    text \"Hello\" font-family=\"Board, serif\"\n"
    );
    fs::write(root.join("app.contract"), source).unwrap();
    let (app, plan, _) = super::compile(&root, false, None).unwrap();
    super::copy_fonts(&root, &plan, &made).unwrap();
    // The files that a build makes under a strict umask.
    for name in ["app", "app.exact"] {
        fs::write(made.join(name), name).unwrap();
        fs::set_permissions(made.join(name), fs::Permissions::from_mode(0o700)).unwrap();
    }
    let package = super::debian(&made, &app, "1", "libc6", &plan).unwrap();
    let mut unpack = Command::new("dpkg-deb");
    let unpack = unpack.arg("--raw-extract").args([&package, &open]).status();
    assert!(unpack.unwrap().success());
    let lib = open.join("usr/lib/org.example.board");
    assert_eq!(fs::read(lib.join(file)).unwrap(), font);
    let mode = |name: &str| lib.join(name).metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!(["", "app", "assets/fonts"].map(mode), [0o755; 3]);
    assert_eq!(["app.exact", file].map(mode), [0o644; 2]);
}

#[cfg(target_os = "linux")]
#[test]
fn seeded_only_a_package_with_an_iframe_lets_its_app_start_a_sandbox() {
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};
    let made = tempfile::tempdir().unwrap();
    let made = made.path();
    let manifest = r#"{"app":{"id":"org.example.notes","name":"Notes"}}"#;
    fs::write(made.join("app.json"), manifest).unwrap();
    for file in ["app", "app.exact"] {
        fs::write(made.join(file), file).unwrap();
    }
    for (name, view, page) in [
        ("plain", r#"text "Hello""#, false),
        ("page", r#"iframe "data:text/html,Hello" sandbox="""#, true),
    ] {
        let source = format!("component App:\n  view:\n    column:\n      {view}\n");
        fs::write(made.join("app.contract"), source).unwrap();
        let (app, plan, _) = super::compile(made, false, None).unwrap();
        let package = super::debian(made, &app, "1", "libc6", &plan).unwrap();
        let root = made.join(name);
        let mut unpack = Command::new("dpkg-deb");
        let unpack = unpack.arg("--raw-extract").args([&package, &root]).status();
        assert!(unpack.unwrap().success());
        let load = root.join("DEBIAN/postinst");
        assert_eq!((root.join("etc").exists(), load.exists()), (page, page));
        if !page {
            continue;
        }
        let read = |file: &str| fs::read_to_string(root.join(file)).unwrap();
        // The kernel applies the profile to this program alone, and it only allows the namespace.
        let program = "/usr/lib/org.example.notes/app";
        assert!(root.join(&program[1..]).is_file());
        let file = "/etc/apparmor.d/org.example.notes";
        let profile = read(&file[1..]);
        let rules =
            format!("\nprofile org.example.notes {program} flags=(unconfined) {{\n  userns,\n}}\n");
        assert!(profile.ends_with(&rules), "{profile}");
        assert_eq!(read("DEBIAN/conffiles"), format!("{file}\n"));
        assert!(read("DEBIAN/postinst").contains(&format!("apparmor_parser -r -T -W {file} ")));
        assert_eq!(load.metadata().unwrap().permissions().mode() & 0o777, 0o755);
        // Compile the profile where the system has AppArmor, without loading it.
        let parsed = Command::new("/usr/sbin/apparmor_parser")
            .args(["--skip-kernel-load", "--skip-cache", "--names"])
            .arg(root.join(&file[1..]))
            .output();
        if let Ok(parsed) = parsed {
            assert_eq!(parsed.stdout, b"org.example.notes\n", "{parsed:?}");
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn seeded_a_package_holds_the_library_of_its_surfaces() {
    use std::{fs, process::Command};
    let made = tempfile::tempdir().unwrap();
    let made = made.path();
    let manifest = r#"{"app":{"id":"org.example.meter","name":"Meter"}}"#;
    fs::write(made.join("app.json"), manifest).unwrap();
    let source = "component App:\n  view:\n    text \"Hello\"\n";
    fs::write(made.join("app.contract"), source).unwrap();
    for file in ["app", "app.exact", super::api::surfaces::FILE] {
        fs::write(made.join(file), file).unwrap();
    }
    let (mut app, plan, _) = super::compile(made, false, None).unwrap();
    for surfaces in [false, true] {
        app.surfaces = surfaces.then(|| super::api::surfaces::Surfaces {
            names: ["meter".to_owned()].into(),
            sha256: String::new(),
        });
        let depends = super::debian_dependencies(&app, &plan, false);
        assert_eq!(depends.contains("libvulkan1"), surfaces);
        let package = super::debian(made, &app, "1", &depends, &plan).unwrap();
        let list = Command::new("dpkg-deb").arg("-c").arg(package).output();
        let list = String::from_utf8(list.unwrap().stdout).unwrap();
        let held = list.contains("./usr/lib/org.example.meter/surface.so\n");
        assert_eq!(held, surfaces, "{list}");
    }
}

/// Add what a presenter must support to the root container of an app's view.
fn with(source: &str, extra: &str) -> String {
    let count = "  state probes = 0\n  action probe:\n    probes = probes + 1\n";
    let (declared, shown) = match extra {
        "text command" => (
            "  action probe:\n    selectText(\"probe\")\n",
            "input id=\"probe\" aria-label=\"Probe\" value=\"a\"\n@button \"Select\" press=probe\n",
        ),
        "context menu" => (count, "text `More ${probes}` contextmenu=probe\n"),
        "panel" => (
            "",
            "button \"More\" popovertarget=\"probe\"\n@column id=\"probe\" popover=\"auto\":\n@  text \"Panel\"\n",
        ),
        "popover action" => (
            "  action probe:\n    showPopover(\"probe\", source=\"more\")\n",
            "button \"More\" id=\"more\" press=probe\n@column id=\"probe\" popover=\"auto\":\n@  text \"Panel\"\n",
        ),
        "field action" => (count, "input aria-label=\"Probe\" value=\"a\" focus=probe\n"),
        "drag" => (
            "",
            "link href=\"/\" draggable=true dataTransfer=DataTransfer(text=\"Tea\"):\n@  text \"Tea\"\n",
        ),
        "translation" => ("", "text t(\"probe\")\n"),
        "sidebar" => (
            "",
            "aside toolbarPlacement=\"sidebar\":\n@  text \"Side\"\n",
        ),
        "frame counts" => {
            let shape = "type Frames = { late: number }\ncomponent ";
            let source = source.replacen("component ", shape, 1);
            return shown_with(
                &source,
                "  resource frames = exactFrames() as shape Frames\n",
                "text `Late ${frames.late}`\n",
            );
        }
        "ranges" => {
            let source = format!("decoration comment color=\"#15803d\"\n{source}");
            return shown_with(
                &source,
                "  state probe = \"\"\n  action probed(next: string):\n    probe = next\n",
                "textarea aria-label=\"Probe\" value=probe input=probed decorations=TextDecorations(value=probe, spans=[])\n",
            );
        }
        "fade" => (
            count,
            "box opacity=(probes > 0 ? 1 : 0.5) transition=\"opacity 1s\":\n@  text \"Fade\"\n",
        ),
        "swipe" => (
            count,
            "column gesture=\"swipe(left, knee=56, commit=110, resistance=0.2)\" swipeleft=probe:\n@  text \"Swipe\"\n",
        ),
        "swipe and a text command" => (
            "  action probe:\n    selectText(\"probe\")\n",
            "input id=\"probe\" aria-label=\"Probe\" value=\"a\"\n@column gesture=\"swipe(left, knee=56, commit=110, resistance=0.2)\" swipeleft=probe:\n@  text \"Swipe\"\n",
        ),
        _ => return source.to_owned(),
    };
    shown_with(source, declared, shown)
}

/// `source` with `declared` before its view and `shown` first inside the root container.
fn shown_with(source: &str, declared: &str, shown: &str) -> String {
    let (before, view) = source.split_once("  view:\n").unwrap();
    // The opening tag of the root container ends with the first colon at the end of a line.
    let (root, rest) = view.split_once(":\n").unwrap();
    let indent = " ".repeat(root.len() - root.trim_start().len() + 2);
    let shown = format!("@{shown}").replace('@', &indent);
    format!("{before}{declared}  view:\n{root}:\n{shown}{rest}")
}

/// Open a package as the program of its presenter does.
pub(super) fn open(
    app: &super::api::App,
    plan: &exact_plan::Plan,
    worker: &Path,
) -> Result<(), String> {
    use super::api::{self, DataWindow, MotionWindow as Window, Provider::*};
    use sha2::{Digest, Sha256};
    let bytes = api::encode(app, plan)?;
    let provider = app.provider(plan);
    match provider {
        // Plain programs link no parser for gestures and none for a data provider.
        Plain | Commands | Transfer => api::decode_desktop::<false, false>(&bytes).map(drop),
        Motion | MotionWindow(Window::Commands) => {
            api::decode_desktop::<true, false>(&bytes).map(drop)
        }
        ScriptHttp | DataTransfer(DataWindow::ScriptHttp) => {
            api::script::decode_sending::<false>(&bytes, provider).map(drop)
        }
        ScriptActor => api::script::decode_actor(&bytes).map(drop),
        AppCode | AppCodeHttp => api::app_code::decode_window::<true>(&bytes, provider).map(drop),
        ScriptAppCode => {
            api::app_code::decode_script_window::<true>(&bytes, provider, false).map(drop)
        }
        ScriptAppCodeHttp => {
            api::app_code::decode_script_window::<true>(&bytes, provider, true).map(drop)
        }
        DataTransfer(DataWindow::Script) => {
            api::script::decode_window::<false>(&bytes, provider).map(drop)
        }
        Local | Reads | Sends | LocalCommands | ReadsCommands | SendsCommands | DataTransfer(_) => {
            api::decode_desktop::<false, true>(&bytes).map(drop)
        }
        MotionWindow(Window::Local | Window::Reads | Window::Sends) => {
            api::decode_desktop::<true, true>(&bytes).map(drop)
        }
        Script | Documents => api::script::decode_window::<false>(&bytes, provider).map(drop),
        MotionWindow(Window::Script | Window::Documents) => {
            api::script::decode_window::<true>(&bytes, provider).map(drop)
        }
        MotionWindow(Window::ScriptHttp) => {
            api::script::decode_sending::<true>(&bytes, provider).map(drop)
        }
        MotionWindow(Window::Origin) => api::origin::decode_moving(&bytes).map(drop),
        Origin | OriginCommands => api::origin::decode(&bytes).map(drop),
        OriginScript => api::origin::decode_script(&bytes).map(drop),
        OriginScriptHttp => api::origin::decode_sending(&bytes).map(drop),
        OriginScriptActor => api::origin::decode_actor(&bytes).map(drop),
        Account | AccountCommands | AccountScript => api::account::decode(&bytes).map(drop),
        Providers if matches!(app.payload, Some(api::Payload::Account(_))) => {
            api::account::decode(&bytes).map(drop)
        }
        Providers => api::providers::decode(&bytes, Sha256::digest(&bytes).into()).map(drop),
        Activities => api::activity::decode(&bytes).map(drop),
        ActivityQueries => api::activity::decode_queries(&bytes, worker).map(drop),
        DrawingActivities => {
            let checksum = bytes.first_chunk().unwrap();
            drawing().decode(&bytes, checksum, worker).map(drop)
        }
        Queries | TimedQueries | QueryCommands => {
            api::live::decode(&bytes, worker, provider).map(drop)
        }
        Facts | TimedFacts | TimedCommands => api::delivery::decode_for(&bytes, provider).map(drop),
        Live => api::delivery::decode_live(&bytes).map(drop),
        Regions => api::regions::decode(&bytes).map(drop),
        World(_) => api::decode(&bytes).map(drop),
    }
}

fn drawing() -> super::api::activity::Drawing {
    super::api::activity::Drawing {
        drawers: vec![("chart".into(), 1)],
        projector: None,
        artwork: None,
    }
}

/// The packager adds what an app needs to the protocol in its package. A presenter that compares
/// the protocol in a way of its own refuses an app that the check accepts.
#[test]
fn seeded_every_presenter_opens_what_the_packager_accepts() {
    use super::api;
    /// The windows that draw an `aside` in the page.
    const PAGED: [&str; 7] = [
        "account",
        "animated-preview",
        "chronobounce",
        "drawing",
        "origin",
        "swarm",
        "updates",
    ];
    const NAMED: &str = r#"{"app":{"id":"org.example.probe","name":"Probe"}}"#;
    const MODULE: &str = r#"{"app":{"id":"org.example.probe","name":"Probe"},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#;
    let read = |path: &str| {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        std::fs::read_to_string(root.join(path)).unwrap()
    };
    let app = |declared: &str| {
        format!("type Clock = {{ epochAtZero: number }}\ntype Told = {{ version: string }}\ncomponent App:\n{declared}  view:\n    column:\n      text \"Hello\"\n")
    };
    let clock = "  resource clock = exactTime() as shape Clock\n";
    let told = "  resource told = exactDelivery() as shape Told\n";
    let two = "  resource two = twice(1) as shape number\n";
    let count = "  resource two = twice(\"a\") as shape number\n";
    let twice = "export const twice = (s: string): number => 2 * s.length;";
    let ask = "  mutation reply as shape string\n  action go:\n    send reply = ask()\n";
    let sends = "import { fetch } from \"exact:http\";\nexport const grants = \"net.fetch https://a.test\";\nexport const ask = (): string => String(fetch(\"https://a.test/\", {}).status);";
    let keeps = "import { fetch } from \"exact:http\";\nexport const grants = \"net.fetch https://a.test\";\nexport const ask = async (): Promise<string> => String((await fetch(\"https://a.test/\", {})).status);";
    let trip = "host/linux/trials/gtk/departure";
    let tracked = read(&format!("{trip}/app.contract"));
    let queried = tracked
        .replace("component App:\n", &format!("component App:\n{two}"))
        .replace("train=101", "train=two");
    let drawn = queried.replace(
        "text \"Mountain View\" font-size=24",
        "canvas surface=chart(two) width=120 height=40",
    );
    let clear = "  action clear:\n    cancelLocal(id=\"one\")\n";
    let module = format!(
        "use cancelLocal from \"@exact/notifications\"\n{}",
        app(clear)
    );
    let loads = |method: &str| {
        let sent = "  mutation two as shape number\n  action go:\n    send two = load()\n";
        let read = "  resource two = load() as shape number\n";
        let source = app(if method.is_empty() { read } else { sent });
        format!("source load() -> number:\n  url \"https://a.test/two\"\n{method}{source}")
    };
    let with_script = |sample: &str| {
        read(&format!("{sample}/app.contract"))
            .replace(
                "  resource wall",
                "  resource two = twice(draft) as shape number else empty()\n  resource wall",
            )
            .replace(
                "    column gap=8:\n",
                "    column gap=8:\n      text two.toString()\n",
            )
    };
    let (origin, account) = ("apps/notes/fixtures/local", "apps/notes/release");
    let asking = read(&format!("{origin}/app.contract"))
        .replace(
            "  resource wall",
            "  mutation reply as shape string\n  resource wall",
        )
        .replace(
            "  action add:",
            "  action go:\n    send reply = ask()\n  action add:",
        );
    let rows = [
        ("exact-linux-reads", loads(""), "", ""),
        (
            "kept pictures",
            format!(
                "source thumb(token: string) -> Image:\n  url \"https://a.test/thumb\"\n  header \"Authorization\" \"Bearer {{token}}\"\n{}",
                app("  state userId = \"one\"\n  resource cover = thumb(\"demo\")\n")
            ),
            "",
            "",
        ),
        ("exact-linux-sends", loads("  method POST\n"), "", ""),
        (
            "exact-linux-local",
            read("apps/notes/app.contract"),
            "apps/notes",
            "",
        ),
        (
            "exact-linux-vector-swarm",
            read("apps/vector-swarm/app.contract"),
            "apps/vector-swarm",
            "",
        ),
        ("exact-linux-desktop", app(""), "", ""),
        (
            "exact-linux-documents",
            read("apps/fieldbook/app.contract"),
            "apps/fieldbook",
            "",
        ),
        (
            "exact-linux-origin",
            read(&format!("{origin}/app.contract")),
            origin,
            "",
        ),
        (
            "exact-linux-account",
            read(&format!("{account}/app.contract")),
            account,
            "",
        ),
        ("exact-linux-provider", module, "", ""),
        ("exact-linux-activities", tracked, trip, ""),
        ("exact-linux-activity-queries", queried, trip, ""),
        ("exact-linux-drawing-activities", drawn, trip, ""),
        ("exact-linux-queries", app(two), "", ""),
        (
            "exact-linux-timed-queries",
            app(&format!("{clock}{two}")),
            "",
            "",
        ),
        (
            "exact-linux-query-commands",
            app(&format!("{two}  action clear:\n    removeAllRanges()\n")),
            "",
            "",
        ),
        ("exact-linux-facts", app(told), "", ""),
        (
            "exact-linux-timed-facts",
            app(&format!("{clock}{told}")),
            "",
            "",
        ),
        ("exact-linux-updates", app(told), "", ""),
        (
            "exact-linux-regions",
            read("apps/sdui-demo/app.contract"),
            "apps/sdui-demo",
            "",
        ),
        (
            "exact-linux-animated-preview",
            read("game/trials/linux/preview/app.contract"),
            "game/trials/linux/preview",
            "",
        ),
        (
            "exact-linux-chronobounce",
            read("apps/chronobounce/app.contract"),
            "apps/chronobounce",
            "",
        ),
        ("exact-linux-script", app(count), "", twice),
        ("exact-linux-script-http", app(ask), "", sends),
        ("exact-linux-script-actor", app(ask), "", keeps),
        (
            "exact-linux-origin-script",
            with_script(origin),
            origin,
            twice,
        ),
        (
            "exact-linux-origin-script-http",
            asking.clone(),
            origin,
            sends,
        ),
        ("exact-linux-origin-script-actor", asking, "", keeps),
        (
            "exact-linux-account-script",
            with_script(account),
            account,
            twice,
        ),
    ];
    let release = api::delivery::Release {
        version: "1",
        build_number: None,
    };
    let opened = std::sync::Mutex::new(std::collections::BTreeSet::new());
    let check = |(row, source, sample, script): (&str, String, &str, &str)| {
        let kept = row == "kept pictures";
        let runner = if kept { "exact-linux-reads" } else { row };
        for extra in [
            "nothing",
            "text command",
            "context menu",
            "panel",
            "popover action",
            "field action",
            "drag",
            "swipe",
            "swipe and a text command",
            "translation",
            "sidebar",
            "fade",
            "ranges",
            "frame counts",
        ] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            std::fs::create_dir(root.join("data")).unwrap();
            let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
            write("app.contract", &with(&source, extra));
            write(
                "app.json",
                match row {
                    "exact-linux-provider" => MODULE,
                    "kept pictures" => {
                        r#"{"app":{"id":"org.example.probe","name":"Probe"},"host":{"linux":{"pictureCache":{"account":"userId","sources":["thumb"]}}}}"#
                    }
                    "exact-linux-script-actor" | "exact-linux-origin-script-actor" => {
                        r#"{"app":{"id":"org.example.probe","name":"Probe"},"dataActor":{"scope":"session-reset","sources":["ask"]}}"#
                    }
                    _ => NAMED,
                },
            );
            write(api::live::FILE, "worker");
            if extra == "translation" {
                std::fs::create_dir(root.join("strings")).unwrap();
                write("strings/en.json", r#"{"probe":"Hello"}"#);
                write("strings/de.json", r#"{"probe":"Hallo"}"#);
            }
            let files: &[&str] = match runner {
                _ if sample.is_empty() => &[],
                "exact-linux-documents" => &["app.json", "app.ts", "store.rs", "writing.ts"],
                _ if sample == trip => &["app.json", "activities.contract"],
                "exact-linux-local" => &["app.json", "app.forma", "data/notes.json"],
                _ => &["app.json"],
            };
            for name in files {
                write(name, &read(&format!("{sample}/{name}")));
            }
            if !script.is_empty() {
                write("app.ts", script);
            }
            // Building an app with a Rust worker compiles it, so make those packages alone.
            let plan = || contract::compile_path(&root.join("app.contract")).map_err(|e| e.message);
            let made = || {
                Ok::<_, String>(match runner {
                    "exact-linux-activity-queries" => {
                        let p = plan()?;
                        (
                            api::activity::product(root, &p, false, Some("sample"), None)?,
                            p,
                        )
                    }
                    "exact-linux-drawing-activities" => {
                        let p = plan()?;
                        (drawing().product(root, &p, "sample", None)?, p)
                    }
                    "exact-linux-queries"
                    | "exact-linux-timed-queries"
                    | "exact-linux-query-commands" => {
                        let p = plan()?;
                        (api::live::product(root, &p, false, "sample", None)?, p)
                    }
                    "exact-linux-updates" => {
                        let p = plan()?;
                        // `#locale` is the compiler's own.
                        let slots = p.slots.iter().map(|s| (p.str(s.name), "probe"));
                        let slots = slots.filter(|(name, _)| !name.starts_with('#'));
                        let slots = slots.collect::<Vec<_>>();
                        (api::delivery::live_product(root, &p, release, &slots)?, p)
                    }
                    _ => {
                        let release = runner.ends_with("facts").then_some(release);
                        let (app, p, _) = super::compile(root, false, release)?;
                        (app, p)
                    }
                })
            };
            let (mut app, plan) = match made() {
                Ok(made) => made,
                Err(reason) => {
                    assert_ne!(extra, "nothing", "{runner}: {reason}");
                    if extra == "frame counts" {
                        // The policy of a linked region admits one pinned document.
                        let cause = match runner {
                            "exact-linux-regions" => "",
                            _ => "A Linux game cannot read `exactFrames()`",
                        };
                        assert!(reason.contains(cause), "{runner}: {reason}");
                    }
                    if extra == "popover action" {
                        // These windows refuse every command but a few.
                        let cause = match runner {
                            "exact-linux-activities" | "exact-linux-activity-queries" => {
                                "A Linux app with live activities has no"
                            }
                            "exact-linux-drawing-activities" => "In a Linux app with a drawing",
                            _ => "popover",
                        };
                        assert!(reason.contains(cause), "{runner}: {reason}");
                    }
                    if extra == "fade" {
                        let cause = "The Linux window of an app with";
                        assert!(reason.contains(cause), "{runner}: {reason}");
                    }
                    continue;
                }
            };
            let worker = root.join(api::live::FILE);
            if api::live::receipt(&app).is_some() {
                api::live::seal(&mut app, &plan, &worker).unwrap();
            }
            if extra == "nothing" {
                assert_eq!(app.provider(&plan).runner(), runner);
            }
            open(&app, &plan, &worker).unwrap_or_else(|e| panic!("{runner}, {extra}: {e}"));
            let parts = super::parts(&app, &plan);
            assert_eq!(
                parts.contains(&(api::PICTURES, api::PICTURES_REPAIR)),
                kept,
                "{row}, {extra}"
            );
            let named = parts.contains(&(api::CONTEXT, api::CONTEXT_REPAIR));
            let optional = matches!(
                runner,
                "exact-linux-queries" | "exact-linux-timed-queries" | "exact-linux-query-commands"
            );
            assert_eq!(
                named,
                optional && matches!(extra, "context menu" | "panel" | "popover action"),
                "{runner}, {extra}"
            );
            let named = parts.contains(&(api::POPOVERS, api::POPOVERS_REPAIR));
            assert_eq!(named, extra == "popover action", "{runner}, {extra}");
            // The build names the first part that a presenter lacks. This one brings the other.
            let menus = |(part, _): &super::Part| [api::CONTEXT, api::POPOVERS].contains(part);
            let first = parts.iter().copied().find(menus);
            assert!(!named || first == Some((api::POPOVERS, api::POPOVERS_REPAIR)));
            let named = parts.contains(&(api::SIDEBAR, api::SIDEBAR_REPAIR));
            assert_eq!(
                named,
                extra == "sidebar" && !PAGED.iter().any(|kind| runner.contains(kind)),
                "{runner}, {extra}"
            );
            let named = parts.contains(&(api::DECORATIONS, api::DECORATIONS_REPAIR));
            assert_eq!(
                named,
                extra == "ranges"
                    && ["activit", "updates"]
                        .iter()
                        .any(|kind| runner.contains(kind)),
                "{runner}, {extra}"
            );
            if extra == "sidebar" {
                assert_eq!(app.provider(&plan).runner(), runner);
            }
            let window = match kept {
                true => "kept pictures",
                false => app.provider(&plan).runner(),
            };
            opened.lock().unwrap().insert((window, extra));
        }
    };
    let tools = exact_js_ts_build::Tools::resolve().is_ok();
    let runs = |runner: &str| tools || !["script", "documents"].iter().any(|t| runner.contains(t));
    std::thread::scope(|all| {
        for row in rows.into_iter().filter(|row| runs(row.0)) {
            all.spawn(|| check(row));
        }
    });
    // A probe that no longer compiles would pass for one that the packager refuses.
    let opened = opened.into_inner().unwrap();
    for wanted in [
        ("exact-linux-account", "translation"),
        ("exact-linux-activities", "sidebar"),
        ("exact-linux-activity-queries", "sidebar"),
        ("exact-linux-activities", "ranges"),
        ("exact-linux-activity-queries", "ranges"),
        ("exact-linux-commands", "ranges"),
        ("exact-linux-commands", "context menu"),
        ("exact-linux-commands", "panel"),
        ("exact-linux-commands", "popover action"),
        ("exact-linux-query-commands", "popover action"),
        ("exact-linux-script", "popover action"),
        ("exact-linux-origin-commands", "popover action"),
        ("exact-linux-origin-commands", "panel"),
        ("exact-linux-queries", "panel"),
        ("exact-linux-query-commands", "panel"),
        ("exact-linux-script", "panel"),
        ("exact-linux-commands", "text command"),
        ("exact-linux-commands-motion", "swipe and a text command"),
        ("exact-linux-documents", "context menu"),
        ("exact-linux-drawing-activities", "ranges"),
        ("exact-linux-desktop", "sidebar"),
        ("exact-linux-documents", "sidebar"),
        ("exact-linux-documents", "text command"),
        ("exact-linux-documents", "translation"),
        ("exact-linux-motion", "swipe"),
        ("exact-linux-origin", "field action"),
        ("exact-linux-origin-commands", "text command"),
        ("exact-linux-origin-motion", "fade"),
        ("exact-linux-origin-script", "text command"),
        ("exact-linux-origin-script-actor", "text command"),
        ("exact-linux-origin-script-http", "text command"),
        ("exact-linux-provider", "sidebar"),
        ("exact-linux-provider", "translation"),
        ("exact-linux-local", "translation"),
        ("exact-linux-queries", "context menu"),
        ("exact-linux-queries", "sidebar"),
        ("exact-linux-query-commands", "context menu"),
        ("exact-linux-query-commands", "fade"),
        ("exact-linux-query-commands", "swipe"),
        ("exact-linux-query-commands", "text command"),
        ("exact-linux-reads", "sidebar"),
        ("exact-linux-reads", "translation"),
        ("exact-linux-reads-transfer", "drag"),
        ("exact-linux-script", "context menu"),
        ("exact-linux-script", "text command"),
        ("exact-linux-script", "translation"),
        ("exact-linux-script-actor", "context menu"),
        ("exact-linux-script-actor", "swipe and a text command"),
        ("exact-linux-script-actor", "translation"),
        ("exact-linux-script-http", "context menu"),
        ("exact-linux-script-http", "sidebar"),
        ("exact-linux-script-http", "text command"),
        ("exact-linux-script-http-transfer", "drag"),
        ("exact-linux-script-transfer", "drag"),
        ("exact-linux-script-motion", "swipe and a text command"),
        ("exact-linux-timed-queries", "context menu"),
        ("kept pictures", "context menu"),
        ("kept pictures", "drag"),
        ("kept pictures", "fade"),
        ("kept pictures", "field action"),
        ("kept pictures", "sidebar"),
        ("kept pictures", "swipe and a text command"),
        ("kept pictures", "text command"),
        ("kept pictures", "translation"),
        ("exact-linux-updates", "ranges"),
        ("exact-linux-updates", "translation"),
    ] {
        assert!(opened.contains(&wanted) || !runs(wanted.0), "{wanted:?}");
    }
    // Its window draws no menus.
    assert!(!opened.contains(&("exact-linux-drawing-activities", "context menu")));
}

#[test]
fn seeded_only_a_package_with_a_photo_recommends_its_decoders() {
    let mut images = exact_linux_api::Images::default();
    images.files.insert("assets/a.png".into(), vec![]);
    let plan = exact_plan::Plan::default();
    assert_eq!(super::recommends(&images, &plan), "");
    images.files.insert("assets/a.heic".into(), vec![]);
    let line = super::recommends(&images, &plan);
    assert!(line.starts_with("Recommends: heif-gdk-pixbuf, ") && line.ends_with('\n'));
}

#[cfg(target_os = "linux")]
#[test]
fn seeded_the_debian_package_has_the_rust_providers() {
    let made = tempfile::tempdir().unwrap();
    let library = "exact_module_meter.so";
    let worker = exact_linux_api::live::FILE;
    for file in ["app", "app.exact", library, worker] {
        std::fs::write(made.path().join(file), file).unwrap();
    }
    let app = exact_linux_api::App {
        id: "example.meter".into(),
        name: "Meter".into(),
        dev: false,
        world: None,
        surfaces: None,
        app_code: None,
        streams: String::new(),
        data_actor: Vec::new(),
        drag_reads: String::new(),
        regions: None,
        workspace: None,
        binding: None,
        payload: Some(exact_linux_api::Payload::Providers(
            exact_linux_api::providers::Linked {
                queries: Some(exact_linux_api::live::Receipt::new("meter-logic", None)),
                ..Default::default()
            },
        )),
        images: Default::default(),
        vectors: Default::default(),
        hint_delays: Default::default(),
        uniform: false,
        updated_ranges: false,
    };
    let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let package = super::debian(made.path(), &app, "1", "libc6", &plan).unwrap();
    let list = std::process::Command::new("dpkg-deb")
        .arg("--contents")
        .arg(package)
        .output()
        .unwrap();
    let list = String::from_utf8(list.stdout).unwrap();
    assert!(
        list.contains(&format!("/example.meter/{library}")),
        "{list}"
    );
    let mut lines = list.lines();
    let worker = lines.find(|line| line.ends_with(&format!("/example.meter/{worker}")));
    assert!(worker.unwrap().starts_with("-rwxr-xr-x"), "{list}");
}

#[test]
fn only_an_app_that_opens_an_address_asks_for_a_presenter_with_web_links() {
    let made = tempfile::tempdir().unwrap();
    let root = made.path();
    let manifest = r#"{"app":{"id":"org.example.help","name":"Help"}}"#;
    std::fs::write(root.join("app.json"), manifest).unwrap();
    for (action, wanted) in [
        ("openURL(\"https://help.example/\")", true),
        ("asked = true", false),
    ] {
        let source = format!("component App:\n  state asked = false\n  action help:\n    {action}\n  view:\n    button \"Help\" press=help aria-keyshortcuts=\"Control+H\"\n");
        std::fs::write(root.join("app.contract"), source).unwrap();
        let (app, plan, _) = super::compile(root, false, None).unwrap();
        assert_eq!(
            app.provider(&plan),
            exact_linux_api::Provider::Commands,
            "{action}"
        );
        let mut parts = super::parts(&app, &plan).into_iter();
        assert_eq!(
            parts.any(|(part, _)| part == exact_linux_api::LINKS),
            wanted,
            "{action}"
        );
    }
}
