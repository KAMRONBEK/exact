use super::*;

/// The bytecode of an `app.ts` that requests under these grants.
pub(in crate::native_views) fn module(grants: &[&str]) -> Vec<u8> {
    let source = "import { fetch } from \"exact:http\";\nfunction ask(url) { return fetch(url); }\nexport { ask };";
    let exports = source.rfind("export {").unwrap()..source.len();
    let ask = [("ask".into(), "ask".into())];
    let input = exact_js_ibex_compile::BundleInput::admit(source, exports.clone(), &ask);
    let input = input.unwrap().with_http();
    let grants: Vec<String> = grants.iter().map(|line| line.to_string()).collect();
    exact_js_ibex_compile::compile_bundle("app.bundle.mjs", &input, Some(exports))
        .unwrap()
        .with_fetch_grants(&grants)
        .bytes
}

const PLAIN: [&str; 3] = [
    "net.fetch local-network",
    "net.fetch http://[fd00::7]:1400",
    "net.fetch http://127.0.0.1:4173",
];

#[test]
fn seeded_only_a_grant_that_reaches_a_local_address_opens_plain_http() {
    let tree = |attribute: &str| {
        format!("N: android=x\n  E: manifest (line=2)\n      E: application (line=5)\n{attribute}          E: activity (line=6)\n")
    };
    let named = "        A: http://schemas.android.com/apk/res/android:networkSecurityConfig(0x01010527)=@0x7f020000\n";
    let read = |text: String, grants: Option<&str>, attribute, file, all| {
        let module = grants.map(|line| module(&[line]));
        let entries = HashMap::from([(if file { FILE } else { "resources.arsc" }, &b""[..])]);
        verify(&tree(attribute), &entries, module.as_deref(), all, |_| {
            Ok(text)
        })
    };
    let check = |grants, attribute, file, all| read(dump(""), grants, attribute, file, all);
    let entries = HashMap::from([(FILE, &b""[..])]);
    let local = "        E: domain (line=1)\n            T: '127.0.0.1'\n";
    let relay = module(&[PLAIN[0]]);
    let video = with_video(PlainHttp::NONE, true);
    for plain in [false, true] {
        let folder = tempfile::tempdir().unwrap();
        let config = config(plain, &video).unwrap();
        stage(folder.path(), "<application/>", &config).unwrap();
        let xml = std::fs::read_to_string(folder.path().join("xml/exact_network.xml")).unwrap();
        assert!(xml.contains("<domain>127.0.0.1</domain>"));
        assert_eq!(xml.contains(NAME), plain);
        let module = plain.then_some(relay.as_slice());
        let check_video =
            |xml| verify_with_app_code(&tree(named), &entries, module, &video, false, |_| Ok(xml));
        let xml = if plain {
            dump(local)
        } else {
            dump("").replace(NAME, LOOPBACK)
        };
        check_video(xml.clone()).unwrap();
        check_video(xml.replace(LOOPBACK, "example.com")).unwrap_err();
        check_video(dump("")).unwrap_err();
    }
    for grant in PLAIN {
        check(Some(grant), named, true, false).unwrap();
        for (attribute, file) in [("", false), (named, false), ("", true)] {
            let why = check(Some(grant), attribute, file, false).unwrap_err();
            assert!(why.contains("lacks res/xml"), "{grant}: {why}");
        }
        // Local development permits all plain HTTP, which a configuration would take back.
        check(Some(grant), "", false, true).unwrap();
        check(Some(grant), named, true, true).unwrap_err();
    }
    let others = [
        "net.fetch https://api.example.com",
        "net.fetch https://[fd00::7]",
        "net.fetch http://example.com",
        "net.fetch http:",
        // A name without the address that it leads to.
        "net.fetch http://localhost:4173",
    ];
    for grant in others.map(Some).into_iter().chain([None]) {
        check(grant, "", false, false).unwrap();
        for (attribute, file) in [(named, true), (named, false), ("", true)] {
            let why = check(grant, attribute, file, false).unwrap_err();
            assert!(why.contains("does not need"), "{grant:?}: {why}");
        }
    }
    // Another file under the same name, such as one that opens every host.
    for more in [
        "    E: base-config (line=1)\n      A: cleartextTrafficPermitted=true\n",
        "        E: domain (line=1)\n            T: 'example.com'\n",
    ] {
        let why = read(dump(more), Some(PLAIN[0]), named, true, false).unwrap_err();
        assert!(why.contains("is not the one that Exact writes"), "{why}");
    }
}

/// The configuration as `aapt2 dump xmltree` prints it, with more lines at its end.
fn dump(more: &str) -> String {
    format!(
        "E: network-security-config (line=1)
    E: domain-config (line=1)
      A: cleartextTrafficPermitted=true
        E: domain (line=1)
          A: includeSubdomains=true
            T: '{NAME}'
{more}"
    )
}

#[test]
fn offline_sources_must_be_local_even_when_they_are_conditional() {
    let image = |expr: &str| {
        let source = format!(
            r#"component App:
  state large = false
  view:
    image {expr} width=96 height=48 alt=""
"#
        );
        contract::compile(&source).unwrap()
    };
    let local = image(r#"(large ? "assets/large.png" : "assets/small.png")"#);
    check_offline(&local, None).unwrap();
    let remote = image(r#"(large ? "https://cdn.invalid/large.png" : "assets/small.png")"#);
    assert!(check_offline(&remote, None).unwrap_err().contains("image"));
    let data = contract::compile(
        r#"source feed() -> string:
  url "https://cdn.invalid/feed"
component App:
  resource event = feed() as shape string else empty()
  view:
    text event
"#,
    )
    .unwrap();
    assert!(check_offline(&data, None).unwrap_err().contains("fetches"));
    let error = check_offline(&local, Some(&module(&PLAIN))).unwrap_err();
    assert!(error.contains("app.ts"), "{error}");
    let socket = module(&["net.websocket wss://a.example.test"]);
    let error = check_offline(&local, Some(&socket)).unwrap_err();
    assert!(error.contains("WebSockets"), "{error}");
}

#[test]
fn an_app_that_calls_nothing_in_its_script_keeps_plain_http_closed() {
    let module = module(&PLAIN);
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(
        folder.path().join("app.json"),
        r#"{"app":{"id":"dev.exact.quiet","name":"Quiet"}}"#,
    )
    .unwrap();
    let compiled = contract::compile("component App:\n  view:\n    text \"Quiet\"\n").unwrap();
    let out = folder.path().join("out");
    super::super::stage_hybrid(&compiled, folder.path(), &out, Some(&module)).unwrap();
    assert!(!out.exists());
}

#[test]
fn the_client_sends_plain_http_under_the_name_that_the_configuration_opens() {
    let client = include_str!("../../../../hybrid/app/src/main/java/exact/android/ibex/AppHttp.kt");
    assert!(client.contains(&format!("const val PLAIN_HTTP = \"{NAME}\"")));
    let folder = tempfile::tempdir().unwrap();
    let manifest = stage(
        folder.path(),
        "<manifest><application android:label=\"a\"/></manifest>",
        &config(true, &PlainHttp::NONE).unwrap(),
    );
    let named = "<application android:networkSecurityConfig=\"@xml/exact_network\" android:label";
    assert!(manifest.unwrap().contains(named));
    let written = std::fs::read_to_string(folder.path().join("xml/exact_network.xml")).unwrap();
    let config = roxmltree::Document::parse(&written).unwrap();
    let opened: Vec<_> = config
        .descendants()
        .filter(|node| node.attribute("cleartextTrafficPermitted") == Some("true"))
        .collect();
    assert_eq!(opened.len(), 1, "{written}");
    assert!(opened[0].has_tag_name("domain-config"));
    let names = opened[0].descendants().filter(|node| node.is_text());
    assert_eq!(names.map(|n| n.text().unwrap()).collect::<Vec<_>>(), [NAME]);
}

#[test]
fn offline_atom_icons_follow_the_face_list() {
    for (icon, allowed) in [
        ("assets/icon.png", true),
        ("https://cdn.invalid/icon.png", false),
    ] {
        let plan = contract::compile(&format!(r#"atom who link="who:"
component App:
  derive faces = [AtomFace(source="[A](who:1)", label="A", icon="{icon}", title="", color="", backgroundColor="", direction="", ariaLabel="")]
  view:
    text "[A](who:1)" markup="markdown" atoms="who" atomFaces=faces
"#)).unwrap();
        assert_eq!(check_offline(&plan, None).is_ok(), allowed, "{icon}");
    }
}

#[test]
fn offline_schemes_ignore_case() {
    for (url, allowed) in [
        ("DATA:image/png;base64,AAAA", true),
        ("HTTPS://cdn.invalid/p.png", false),
    ] {
        let plan = contract::compile(&format!(
            "component App:\n  view:\n    image \"{url}\" width=24 height=24 alt=\"\"\n"
        ))
        .unwrap();
        assert_eq!(check_offline(&plan, None).is_ok(), allowed, "{url}");
    }
}

#[test]
fn offline_frame_navigation() {
    let plan = contract::compile(
        r#"component App:
  action next:
    navigate("tab", "https://example.com/next")
  view:
    column:
      button "Next" press=next
      iframe "data:text/html,hello" id="tab"
"#,
    )
    .unwrap();
    assert!(check_offline(&plan, None).unwrap_err().contains("navigate"));
}

#[test]
fn offline_sources_need_bytecode() {
    let plan = contract::compile(
        "component App:\n  resource r = fetch() as shape string\n  view:\n    text r\n",
    )
    .unwrap();
    assert!(check_offline(&plan, None).unwrap_err().contains("app.ibc"));
    check_offline(&plan, Some(&module(&[]))).unwrap();
}

#[test]
fn offline_checks_each_media_and_frame_address() {
    for view in [
        r#"video "https://cdn.invalid/clip.mp4""#,
        r#"video "assets/clip.mp4" poster="https://cdn.invalid/frame.png""#,
        r#"video "assets/clip.mp4" audiovisualBackgroundPlaybackPolicy="continuesIfPossible"
      metadata=MediaMetadata(title="", artist="", album="", artwork="https://cdn.invalid/art.png")"#,
        r#"audio "https://cdn.invalid/song.mp3""#,
        r#"iframe "https://cdn.invalid/page""#,
    ] {
        let plan = contract::compile(&format!("component App:\n  view:\n    {view}\n")).unwrap();
        assert!(check_offline(&plan, None).is_err(), "{view}");
    }
}

#[test]
fn compiled_code_opens_the_addresses_of_its_grants_and_no_others() {
    let grants = |lines: &[&str]| exact_grants::GrantSet::parse(&lines.join("\n")).unwrap();
    let hosts = grants(&[
        "net.fetch http://127.0.0.1:4173",
        "net.fetch http://[fd00::7]:1400",
        "net.fetch https://api.example.com",
        "net.fetch http://example.com",
    ]);
    let opened = config(false, &hosts.plain_http()).unwrap();
    let video = with_video(hosts.plain_http(), true);
    assert_eq!(config(false, &video).unwrap(), opened);
    let other = grants(&["net.fetch http://[fd00::7]:1400"]).plain_http();
    assert_eq!(config(false, &with_video(other, true)).unwrap(), opened);
    assert!(opened.contains("<domain>127.0.0.1</domain><domain>fd00::7</domain></domain-config>"));
    assert!(
        !opened.contains("example.com") && !opened.contains(NAME),
        "{opened}"
    );
    let network = grants(&["net.fetch local-network"]).plain_http();
    assert!(config(true, &network).unwrap().contains("<base-config"));
    let closed = grants(&["net.fetch https://api.example.com"]).plain_http();
    assert_eq!(config(false, &closed), None);

    let tree = "N: android=x\n  E: manifest (line=2)\n      E: application (line=5)\n        A: http://schemas.android.com/apk/res/android:networkSecurityConfig(0x01010527)=@0x7f020000\n";
    let entries = HashMap::from([(FILE, &b""[..])]);
    let read = "E: network-security-config (line=1)\n    E: domain-config (line=1)\n        E: domain (line=1)\n            T: '127.0.0.1'\n        E: domain (line=1)\n            T: 'fd00::7'\n";
    let check = |plain: &PlainHttp| {
        verify_with_app_code(tree, &entries, None, plain, false, |_| Ok(read.into()))
    };
    check(&hosts.plain_http()).unwrap();
    assert!(check(&network).unwrap_err().contains("not the one"));
    assert!(check(&closed).unwrap_err().contains("does not need"));
}

#[test]
fn offline_allows_model_clears_but_refuses_downloads() {
    let source = r#"component App:
  mutation shown as shape bool
  action choose:
    send shown = loadModel("world", "stage", "https://example.org/cup.model")
  view:
    column:
      canvas surface=world() width=80 height=48
      button "Choose" press=choose
"#;
    let load = contract::compile(source).unwrap();
    let clear = source
        .replace("loadModel", "unloadModel")
        .replace(r#", "https://example.org/cup.model""#, "");
    check_offline(&contract::compile(&clear).unwrap(), None).unwrap();
    assert!(check_offline(&load, None)
        .unwrap_err()
        .contains("loadModel"));
}
