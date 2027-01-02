use crate::tests::addressed;

#[test]
fn a_module_file_beyond_the_split_policy_is_named() {
    for (path, js, beyond) in [
        ("a.js", "export const twice=n=>n*2", false),
        ("a.js", "const evaluate=1,functional=2,Workers=3", false),
        ("a.js", "new Worker(url)", true),
        ("a.js", "navigator.serviceWorker.register(url)", true),
        ("a.js", "await WebAssembly.instantiate(bytes)", true),
        ("a.js", "new Function('return 1')", true),
        ("a.js", "document.createElement('script')", true),
        ("a.js", "document.createElement('SCRIPT')", true),
        ("a.js", "import x from 'https://cdn.example/x.js'", true),
        ("a.js", "await import(`https://cdn.example/x.js`)", true),
        ("a.js", "await import('//cdn.example/x.js')", true),
        ("a.js", "import x from 'HTTPS://cdn.example/x.js'", true),
        ("a.js", "await fetch('https://api.example/x')", false),
        ("a.js", "import x from './x.js' // the local one", false),
        ("a.wasm", "", true),
    ] {
        let named = |own, verified| {
            let workers = crate::chunk_api::Workers { own, verified };
            super::beyond_policy(path, js.as_bytes(), workers)
        };
        assert_eq!(named(false, false), beyond, "{path} {js}");
        // The policy of an app with workers of its own admits them.
        let worker = js.contains("Worker(") || js.contains("serviceWorker");
        assert_eq!(named(true, false), beyond && !worker, "{path} {js}");
        // A module in Rust needs WebAssembly and a worker from the text of a script.
        let rust = js.contains("new Worker(") || js.contains("WebAssembly") || path == "a.wasm";
        assert_eq!(named(false, true), beyond && !rust, "{path} {js}");
    }
}

#[test]
fn beta_package_keyboard_and_clipboard_bundle_pay_for_use() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    std::fs::create_dir(&app).unwrap();
    let (kb_pkg, clip_pkg) = (
        format!("{}/keyboard", "@exact"),
        format!("{}/clipboard", "@exact"),
    );
    std::fs::write(
        app.join("app.json"),
        format!(
            r#"{{"app":{{"id":"dev.exact.modtest","name":"ModTest"}},"packages":["{kb_pkg}","{clip_pkg}"],"grants":["clipboard.write"]}}"#
        ),
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        format!(
            r#"use dismiss from "{kb_pkg}"
use writeText from "{clip_pkg}"

component App
  state copied = false
  action copy
    writeText(text="hello")
    dismiss()
    copied = true
  view
    column
      button press=copy testId="copy"
        text (copied ? "Copied" : "Copy")
"#
        ),
    )
    .unwrap();
    let out = temp.path().join("out");
    let html = crate::tests::publish(&app, &out);
    let scripts = [
        "exact-modules.*.mjs",
        "exact-pkg/keyboard/*/keyboard.mjs",
        "exact-pkg/clipboard/*/clipboard.mjs",
    ];
    // Pay-for-use: unused calls, packages and auth callback are not emitted.
    assert!(!out.join("exact-pkg/oauth").exists());
    assert!(!out.join(".exact/auth/callback").exists());
    for script in scripts {
        let file = addressed(&out, script).expect(script);
        let url = file.strip_prefix(&out).unwrap().to_str().unwrap();
        let load = format!("import(\"./{url}\")");
        assert!(html.contains(&load), "{load}: {html}");
    }
    let host = std::fs::read_to_string(addressed(&out, scripts[0]).unwrap()).unwrap();
    for unused in ["mountView", "viewProps", "mounted.decode"] {
        assert!(!host.contains(unused), "viewless host included {unused}");
    }
    let clipboard = std::fs::read_to_string(addressed(&out, scripts[2]).unwrap()).unwrap();
    assert!(clipboard.contains("writeText"));
    for unused in [
        "sanitizeHtml",
        "writeHtml",
        "writeUrl",
        "text/html",
        "blockquote",
        "mailto:",
        "writeImage",
        "createImageBitmap",
        "MAX_PIXELS",
        "readImage",
        "ObjectURL",
    ] {
        assert!(!clipboard.contains(unused), "{unused}: {clipboard}");
    }
}

#[test]
fn a_page_allows_the_blobs_that_its_picture_calls_load() {
    let temp = tempfile::tempdir().unwrap();
    use exact_module_schema::local::{clipboard, vision};
    let (vision, clipboard) = (vision::PACKAGE_ID, clipboard::PACKAGE_ID);
    let crop = "cropImage(image=photo, crop=VisionBox(x=0, y=0, width=1, height=1))";
    let resize = "resizeImage(image=photo)";
    for (package, names, shape, call, fetches, shows) in [
        (vision, "cropImage, VisionBox", "string", crop, true, false),
        (
            vision,
            "resizeImage, ResizedImage",
            "ResizedImage",
            resize,
            true,
            true,
        ),
        (
            clipboard,
            "writeImage",
            "unit",
            "writeImage(source=photo)",
            true,
            false,
        ),
        (
            clipboard,
            "readImage, ClipboardImage",
            "ClipboardImage",
            "readImage()",
            false,
            true,
        ),
    ] {
        let name = &call[..call.find('(').unwrap()];
        let (app, out) = (temp.path().join(name), temp.path().join("site").join(name));
        std::fs::create_dir(&app).unwrap();
        let contract = format!(
            "use {names} from \"{package}\"\n\ncomponent App:\n  state photo = \"\"\n  mutation done as shape {shape}\n  action run:\n    send done = {call}\n  view:\n    button \"Run\" press=run\n"
        );
        std::fs::write(app.join("app.contract"), contract).unwrap();
        let manifest = serde_json::json!({
            "app": {"id": "org.exact.fixture.blobs", "name": "Blobs"},
            "packages": [package],
            "grants": ["clipboard.read", "clipboard.write"],
            "host": {"web": {"csp": {
                "connect-src": ["https://example.com"],
                "img-src": ["https://example.com"],
            }}},
        });
        std::fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let built = crate::build(&crate::tests::options(&app, &out));
        let built = serde_json::to_string(&built).unwrap();
        for (policy, blobs) in [
            ("connect-src 'self' https://example.com", fetches),
            ("img-src 'self' data: https://example.com", shows),
        ] {
            assert!(built.contains(policy), "{name}: {built}");
            let allowed = built.contains(&format!("{policy} blob:"));
            assert_eq!(allowed, blobs, "{name}: {policy}");
        }
    }
}

#[test]
fn only_a_page_that_pastes_pictures_links_their_reader() {
    let temp = tempfile::tempdir().unwrap();
    let samples = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../modules/packages/clipboard/tests");
    for (sample, pastes) in [("paste-picture", true), ("paste", false)] {
        let (app, out) = (
            temp.path().join(sample),
            temp.path().join("site").join(sample),
        );
        std::fs::create_dir(&app).unwrap();
        std::fs::copy(
            samples.join(sample).join("app.contract"),
            app.join("app.contract"),
        )
        .unwrap();
        let manifest = std::fs::read(samples.join(sample).join("app.json")).unwrap();
        let mut manifest: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
        manifest["host"]["web"]["csp"]["img-src"] = serde_json::json!(["https://example.com"]);
        std::fs::write(app.join("app.json"), manifest.to_string()).unwrap();
        let built = crate::build(&crate::tests::options(&app, &out));
        let built = serde_json::to_string(&built).unwrap();
        // The page shows a pasted picture under a policy that names the sources of pictures.
        let policy = "img-src 'self' data: https://example.com";
        assert!(built.contains(policy), "{built}");
        let blobs = built.contains(&format!("{policy} blob:"));
        assert_eq!(blobs, pastes, "{built}");
        let module = addressed(&out, "exact-pkg/clipboard/*/clipboard.mjs").unwrap();
        let module = std::fs::read_to_string(module).unwrap();
        for part in ["readImage", "createImageBitmap", "ObjectURL"] {
            assert_eq!(module.contains(part), pastes, "{sample}: {part}");
        }
        for part in ["writeImage", "writeHtml"] {
            assert!(!module.contains(part), "{sample}: {part}");
        }
        let runtime = addressed(&out, "exact-modules.*.mjs").unwrap();
        let runtime = std::fs::read_to_string(runtime).unwrap();
        assert_eq!(runtime.contains("readImage"), pastes, "{sample}");
    }
}

#[test]
fn a_page_finds_the_pictures_that_it_copies() {
    let temp = tempfile::tempdir().unwrap();
    let (app, out) = (temp.path().join("app"), temp.path().join("out"));
    std::fs::create_dir_all(app.join("assets")).unwrap();
    let sample = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../modules/packages/clipboard/tests/image");
    for file in [
        "app.json",
        "app.contract",
        "assets/badge.png",
        "assets/photo.jpg",
    ] {
        std::fs::copy(sample.join(file), app.join(file)).unwrap();
    }
    let source = std::fs::read_to_string(app.join("app.contract")).unwrap();
    // The page looks a picture up by the name of its file, and copies no drawing.
    let source = source
        .replace("assets/badge.png", "./assets/badge.png?v=1")
        .replace(
            "gap=16:",
            "gap=16:\n      image \"assets/mark.svg\" alt=\"Mark\" width=9 height=9",
        );
    std::fs::write(app.join("app.contract"), source).unwrap();
    let mark =
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 9 9"><path d="M0 0h9v9z"/></svg>"#;
    std::fs::write(app.join("assets/mark.svg"), mark).unwrap();
    let html = crate::tests::publish(&app, &out);
    // Nothing names the photo in full.
    let published = std::fs::read_dir(out.join("assets")).unwrap();
    let mut published: Vec<_> = published.map(|file| file.unwrap().path()).collect();
    published.sort_by_key(|file| file.extension().map(ToOwned::to_owned));
    let [picture, _drawing] = &published[..] else {
        panic!("expected a picture and a drawing: {published:?}")
    };
    assert_eq!(
        std::fs::read(picture).unwrap(),
        std::fs::read(sample.join("assets/badge.png")).unwrap()
    );
    let url = picture.strip_prefix(&out).unwrap().to_str().unwrap();
    let named = format!(r#""clipboard":{{"images":{{"assets/badge.png":"/{url}"}}}}"#);
    assert!(html.contains(&named), "{named}: {html}");
    let module = addressed(&out, "exact-pkg/clipboard/*/clipboard.mjs").unwrap();
    assert!(std::fs::read_to_string(module)
        .unwrap()
        .contains("createImageBitmap"));

    // `assets` in `app.json` adds a picture that only a computed name reaches.
    let manifest = std::fs::read_to_string(app.join("app.json")).unwrap();
    let listed = manifest.replacen('{', r#"{"assets": ["assets/photo.jpg"],"#, 1);
    std::fs::write(app.join("app.json"), listed).unwrap();
    let html = crate::tests::publish(&app, &temp.path().join("listed"));
    assert!(html.contains(r#""assets/photo.jpg":"/assets/"#), "{html}");
}

#[test]
fn app_owned_native_view_bundles_modules_web_and_refuses_missing_module() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    std::fs::create_dir_all(app.join("modules/web")).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"name":"MapApp","app":{"id":"dev.exact.mapapp","name":"MapApp"},"modules":["map-view"]}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("modules/web/index.js"),
        "export const abi = 1;\nexport const roster = { 'map-view': {} };\nexport function create(tag, el, props, emit) { el.textContent = props; return { el }; }\nexport function setProps(h, props) { h.el.textContent = props; }\nexport function destroy(h) { h.el.textContent = ''; }\n",
    )
    .unwrap();
    std::fs::write(
        app.join("modules/web/helper.js"),
        "export const version = 1;\n",
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"component App
  state zoom = 12
  state last = ""
  action onMsg(msg: string)
    last = msg
  action zoomIn
    zoom = zoom + 1
  view
    column
      map-view city="sf" level=zoom message=onMsg width=300 height=200 testId="map"
      button press=zoomIn testId="zoom"
        text "Zoom"
      text last testId="last"
"#,
    )
    .unwrap();
    let out = temp.path().join("site");
    let html = crate::tests::publish(&app, &out);
    let host = addressed(&out, "exact-modules.*.mjs").unwrap();
    let host = std::fs::read_to_string(host).unwrap();
    assert!(host.contains("mounted.mountView"));
    assert!(host.contains("mounted.decode"));
    // The host loads once the session script has left the stack.
    assert!(
        html.contains("$modReady=Promise.resolve().then(()=>import("),
        "{html}"
    );
    for helper in [
        "function pinned",
        "function latestValues",
        "function localCall",
        "function convert",
    ] {
        assert!(!host.contains(helper), "legacy view loaded {helper}");
    }
    assert!(host.len() < 13_000, "legacy host: {} bytes", host.len());
    let entry = addressed(&out, "exact-app-modules/*/index.js").unwrap();
    assert!(entry.with_file_name("helper.js").is_file());
    assert!(html.contains("<map-view"), "{html}");
    assert!(html.contains("$modMountView("), "{html}");
    assert!(html.contains("$modUnmountView("), "{html}");
    let url = entry.strip_prefix(&out).unwrap().to_str().unwrap();
    assert!(html.contains(&format!("import(\"./{url}\")")), "{html}");

    // W1 negative control: removing modules/web/index.js causes build refusal for NativeView.
    std::fs::remove_file(app.join("modules/web/index.js")).unwrap();
    let missing = crate::build(&crate::tests::options(
        &app,
        &temp.path().join("site-missing"),
    ));
    assert_ne!(
        missing.exit_code, 0,
        "NativeView without modules/web/index.js must refuse"
    );
}

#[test]
fn passkeys_link_only_the_requested_operations() {
    let apps =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules/packages/passkeys/tests");
    for (name, probe) in [
        ("signing", false),
        ("probe", true),
        ("details", false),
        ("support", false),
    ] {
        let out = tempfile::tempdir().unwrap();
        crate::tests::publish(&apps.join(name), out.path());
        let path = addressed(out.path(), "exact-pkg/passkeys/*/passkeys.mjs").unwrap();
        let script = std::fs::read_to_string(path).unwrap();
        assert_eq!(script.contains("getClientCapabilities"), probe);
        assert_eq!(script.contains("ceremony"), name == "signing");
        assert_eq!(script.contains("isSupported"), name == "support");
        assert_eq!(script.contains("NotAllowedError"), name == "signing");
        assert!(!script.contains("immediateGet"));
        assert_eq!(
            script.contains("signalCurrentUserDetails"),
            name == "details"
        );
    }
}

#[test]
fn app_icon_publishes_both_calls() {
    let root = contract::root::sdk_root().join("modules/packages/app-icon/tests/settings");
    let temp = tempfile::tempdir().unwrap();
    let out = temp.path().join("out");
    let html = crate::tests::publish(&root, &out);
    let adapter = addressed(&out, "exact-pkg/app-icon/*/app-icon.mjs").unwrap();
    let status = std::process::Command::new("node")
        .args([
            "--input-type=module",
            "-e",
            r#"
import assert from "node:assert/strict";
import { pathToFileURL } from "node:url";
const module = await import(pathToFileURL(process.argv[1]));
const userActivation = { isActive: false };
const doc = { defaultView: { navigator: { userActivation } }, hidden: false };
const api = module.implementation?.({ root: { ownerDocument: doc } }) ?? module;
assert.deepEqual(api.appIcon(), { available: false, icon: null, icons: [] });
const refusal = { message: "Presentation needs a foreground user action" };
assert.throws(() => api.setAppIcon(), refusal);
userActivation.isActive = true;
assert.throws(() => api.setAppIcon(), /unavailable/);
doc.hidden = true;
assert.throws(() => api.setAppIcon(), refusal);
"#,
        ])
        .arg(adapter)
        .status()
        .unwrap();
    assert!(status.success());
    for name in ["appIcon", "setAppIcon"] {
        assert!(html.contains(name), "{name}");
    }
}

#[test]
fn pages_sharing_a_reader_check_their_own_inline_imports() {
    let compiled = contract::compile("component App:\n  view:\n    text \"Pages\"\n").unwrap();
    let mut plan = crate::plan::Plan::new(&compiled);
    plan.facts.modules.browser = true;
    plan.facts.modules.host = "host.mjs".into();

    let load = r#"import("./host.mjs")"#;
    let reader = r#"<script src="/reader.js"></script>"#;
    let inline = format!("<script>{load}</script>{reader}");
    let mut files = std::collections::BTreeMap::new();
    files.insert("reader.js".into(), load.as_bytes().to_vec());
    let mut docs = Vec::new();
    for (i, body) in [reader, &inline, "", reader].iter().enumerate() {
        let file = format!("{i}.html");
        let html = format!("<html><head></head><body>{body}</body></html>");
        files.insert(file.clone(), html.into_bytes());
        docs.push((format!("/{i}"), file));
    }
    crate::startup_modules::request(&plan, &docs, &mut files);
    let preload = r#"rel="modulepreload" href="./host.mjs""#;
    for (i, (_, file)) in docs.iter().enumerate() {
        let page = std::str::from_utf8(&files[file]).unwrap();
        assert_eq!(page.contains(preload), i == 0 || i == 3);
    }
}

#[test]
fn the_first_resource_requests_its_host_and_provider_together() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    std::fs::create_dir_all(app.join("modules/web")).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"name":"Label","app":{"id":"dev.exact.label","name":"Label"},"modules":["app-sources"]}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("modules/web/index.mjs"),
        "export function label() { return 'ready' }",
    )
    .unwrap();
    for (name, gate) in [("open", ""), ("later", " when show")] {
        std::fs::write(
            app.join("app.contract"),
            format!(
                r#"component App:
  state show = false
  resource copy = label(){gate} as shape string else empty()
  action reveal
    show = true
  view:
    button press=reveal:
      text copy
"#
            ),
        )
        .unwrap();
        let out = temp.path().join(name);
        let html = crate::tests::publish(&app, &out);
        let head = html.split_once("</head>").unwrap().0;
        for prefix in ["exact-modules.", "exact-app-modules/"] {
            let link = format!(r#"rel="modulepreload" href="./{prefix}"#);
            assert_eq!(
                head.matches(&link).count(),
                usize::from(gate.is_empty()),
                "{name}: {prefix}"
            );
            assert!(
                html.contains(&format!(r#"import("./{prefix}"#)),
                "{name}: {prefix}"
            );
        }
    }
}
