use super::{run, Files};

/// The check reads a provider's declaration on any computer and compiles nothing.
#[test]
fn seeded_windows_checks_that_an_app_brings_its_own_provider() {
    const APP: &[u8] = b"use read from \"local/meter\"
component App:
  mutation reading as shape string
  action start:
    send reading = read(value=\"sample\")
  view:
    button \"Read\" press=start
";
    const DECLARED: &str = "module:\n  async read(value: string) -> string\n";
    const PROVIDER: &str = "modules/meter/windows/lib.rs";
    let check = |grants: &str, module: &str, providers: &[&str]| {
        let manifest = format!(
            r#"{{"app":{{"id":"org.exact.meter","name":"Meter"}},"packages":["local/meter"],"grants":[{grants}]}}"#
        );
        let mut files: Vec<(&str, &[u8])> = vec![
            ("app.contract", APP),
            ("app.json", manifest.as_bytes()),
            ("modules/meter/module.contract", module.as_bytes()),
        ];
        let source = br#"compile_error!("only a build compiles Rust");"#;
        files.extend(providers.iter().map(|name| (*name, source.as_slice())));
        let (out, dir) = run("exact check windows", &files);
        assert!(!dir.0.join("target").exists());
        let found = out.findings.iter().map(|f| f.message.as_str());
        (out.exit_code, found.collect::<Vec<_>>().join("\n"))
    };
    assert_eq!(check("", DECLARED, &[PROVIDER]), (0, String::new()));
    let clipboard = DECLARED.replace("module:\n", "module:\n  requires clipboard.write\n");
    let allowed = check(r#""clipboard.write""#, &clipboard, &[PROVIDER]);
    assert_eq!(allowed, (0, String::new()));

    let photos = clipboard.replace("clipboard.write", "photos.read");
    let stream = format!("{DECLARED}  stream events(from: number): string lossless(4)\n");
    assert_eq!(check("", &stream, &[PROVIDER]), (0, String::new()));
    let live = format!("{DECLARED}  value level: number\n");
    let second = "modules/meter/windows/other.rs";
    let providers = [PROVIDER];
    for (grants, module, providers, reason) in [
        ("", DECLARED, &[][..], "modules/meter/windows/app.rs"),
        ("", DECLARED, &[PROVIDER, second], "Found \"other.rs\""),
        (
            "",
            &clipboard,
            &providers,
            "Add `clipboard.write` to grants",
        ),
        (r#""photos.read""#, &photos, &providers, "photos.read"),
        (
            "",
            &DECLARED.replace("async", "present"),
            &providers,
            "`async`",
        ),
        ("", &live, &providers, "as a `latest-value` stream"),
    ] {
        let (code, found) = check(grants, module, providers);
        assert!(code == 1 && found.contains(reason), "{reason}: {found}");
    }
}

/// Both open a page of the app in another window. Linux opens only https addresses in the browser.
#[test]
fn the_desktops_say_which_addresses_open_with_a_blank_target() {
    let routed = "routes nav:\n  home \"/\"\n  item \"/item/:id\"\n";
    let check = |routes: &str, link: &str| {
        let source = format!(
            "{routes}component App:\n  state id = \"a\"\n  state place = \"/item/1\"\n  state chosen: string? = none\n  action edit(value: string):\n    place = value\n    chosen = some(value)\n  view:\n    column:\n      input value=place input=edit aria-label=\"Address\"\n      match chosen:\n        some(found):\n          {link}:\n            text \"Open\"\n"
        );
        ["linux", "windows"].map(|host| {
            let files: Files = &[("app.contract", source.as_bytes())];
            let (out, _) = run(&format!("exact check {host}"), files);
            let found = out.findings.iter();
            let refused = found.filter(|f| f.message.contains("in the person's browser. Start"));
            assert_eq!(
                out.findings.len(),
                refused.count(),
                "{link}: {:?}",
                out.findings
            );
            out.exit_code
        })
    };
    let wrong: Vec<_> = [
        ("https://example.com/a", [0, 0], [0, 0]),
        ("https://example.com/${id}", [0, 0], [0, 0]),
        ("https://example.com/${found}", [0, 0], [0, 0]),
        (
            "https://example.com/?q=${encodeURIComponent(id)}#top",
            [0, 0],
            [0, 0],
        ),
        (
            r#"https://example.com/${id == "a" ? "de" : id}/${id.length + 1}"#,
            [0, 0],
            [0, 0],
        ),
        (
            r#"${id == "a" ? "https://example.com/a" : "https://example.com/b"}"#,
            [0, 0],
            [0, 0],
        ),
        (
            r#"${id == "a" ? "https://example.com/a" : ""}"#,
            [0, 0],
            [0, 0],
        ),
        ("${place}", [0, 0], [0, 0]),
        ("http://example.com/${id}", [1, 0], [1, 0]),
        (
            r#"${id == "a" ? "http://example.com/a" : "https://example.com/b"}"#,
            [1, 0],
            [1, 0],
        ),
        ("/item/1", [1, 1], [0, 0]),
        ("mailto:${id}", [1, 1], [1, 1]),
        ("//example.com/${id}", [1, 1], [1, 1]),
        (
            r#"${id == "a" ? "https://example.com/a" : "/item/1"}"#,
            [1, 1],
            [0, 0],
        ),
    ]
    .into_iter()
    .flat_map(|(address, plain, with_routes)| {
        let whole = address.strip_prefix("${").and_then(|a| a.strip_suffix('}'));
        let href = whole.map_or_else(|| format!("`{address}`"), |value| format!("({value})"));
        let link = format!(r#"link href={href} target="_BLANK""#);
        [("", plain), (routed, with_routes)]
            .map(|(routes, expected)| (check(routes, &link), expected, link.clone()))
    })
    .filter(|(found, expected, _)| found != expected)
    .collect();
    assert!(wrong.is_empty(), "{wrong:#?}");
    for (link, expected) in [
        (r#"link href=path("item", id) target="_blank""#, [0, 0]),
        (
            r#"link href="https://example.com/a" target="editor""#,
            [1, 1],
        ),
        (r#"link href="/item/1" window="new""#, [0, 0]),
        (r#"link href="/item/1" window="reuse""#, [0, 0]),
        (r#"link href="/item/1" window="auto""#, [0, 0]),
        (r#"link href=place window="new""#, [0, 0]),
        (r#"link href="https://example.com/a" window="new""#, [1, 1]),
    ] {
        assert_eq!(check(routed, link), expected, "{link}");
    }
}

/// The worker that answers module calls has no HTTP client.
#[test]
fn seeded_windows_refuses_module_calls_beside_http_in_typescript() {
    let check = |source: &[u8]| {
        let files: Files = &[
            (
                "app.contract",
                b"component App:\n  resource name = title() as shape string else empty()\n  view:\n    text name\n",
            ),
            (
                "app.json",
                br#"{"app":{"id":"org.exact.meter","name":"Meter"},"packages":["local/meter"]}"#,
            ),
            ("modules/meter/module.contract", b"module:\n  async read() -> string\n"),
            ("modules/meter/windows/lib.rs", b""),
            ("app.ts", source),
        ];
        let (out, _) = run("exact check windows", files);
        let found = out.findings.iter().map(|f| f.message.as_str());
        (out.exit_code, found.collect::<Vec<_>>().join("\n"))
    };
    let own = check(b"export async function title(): Promise<string> { return \"Meter\"; }");
    let module = check(
        br#"import { read } from "local/meter";
export async function title(): Promise<string> { return await read(); }"#,
    );
    let both = check(
        br#"import { fetch } from "exact:http";
export const grants = "net.fetch https://example.com";
import { read } from "local/meter";
export async function title(): Promise<string> {
  await fetch("https://example.com/title");
  return await read();
}"#,
    );
    // The bundle leaves out a call that no function of the page reaches.
    let unused = check(
        br#"import { read } from "local/meter";
const again = () => read();
export async function title(): Promise<string> { return "Meter"; }"#,
    );
    if exact_js_ts_build::Tools::resolve().is_err() {
        assert!(own.1.contains("EXACT_TS_TOOLS_DIR"), "{own:?}");
        return;
    }
    assert_eq!(own, (0, String::new()));
    assert_eq!(unused, own);
    assert_eq!(module, own);
    assert!(
        both.0 == 1
            && both
                .1
                .contains("both call a native module and import `exact:http`"),
        "{both:?}"
    );
}

#[test]
fn a_uniform_windows_app_has_its_own_program_and_the_same_motion() {
    let run = |command: &str, renderer: &str, style: &str| {
        let source = format!(
            "component App:\n  state read = false\n  action start:\n    read = true\n  view:\n    column{style}:\n      text(\"Ready\", role=\"heading\", aria-level=1)\n      button \"Read\" press=start\n"
        );
        let manifest = format!(
            r#"{{"app":{{"id":"org.exact.alike","name":"Alike"}},"renderer":"{renderer}"}}"#
        );
        let files: Files = &[
            ("app.contract", source.as_bytes()),
            ("app.json", manifest.as_bytes()),
        ];
        let out = run(command, files).0;
        let found = out.findings.iter().map(|f| f.message.as_str());
        let found = found.collect::<Vec<_>>().join("\n");
        (out.result["build_mode"].clone(), found)
    };
    for (renderer, mode) in [("platform", "local-stamp"), ("uniform", "local-cargo")] {
        let (made, found) = run("exact build windows --plan", renderer, "");
        assert_eq!((made.as_str(), &*found), (Some(mode), ""));
        for style in [
            "(scale=2)",
            r#"(transform="skewX(-3deg) scaleY(1.06)", transform-origin="50% 0")"#,
            r#"(opacity=(read ? 1 : 0.5), transition="opacity 1s")"#,
        ] {
            let (_, found) = run("exact check windows", renderer, style);
            assert_eq!(found, "", "{renderer} {style}");
        }
    }
}

#[test]
fn a_uniform_windows_app_may_have_a_canvas_or_a_picture_cache() {
    let canvas = r#"component App:
  view:
    canvas surface=meter() width=100 height=48 aria-label="Level"
"#;
    let cached = r#"source thumb(id: string, token: string) -> Image:
  url "https://example.com/{id}"
  header "Authorization" "Bearer {token}"
component App:
  state userId = "one"
  resource cover = thumb("a", "first") when userId != ""
  view:
    image cover.src alt="Cover" width=40 height=20
"#;
    for (page, setting) in [
        (canvas, r#""surfaces":{"meter":"meter_view::Meter"}"#),
        (
            cached,
            r#""host":{"windows":{"pictureCache":{"account":"userId","sources":["thumb"]}}}"#,
        ),
    ] {
        let app = format!(
            r#"{{"app":{{"id":"org.exact.meter","name":"Meter"}},"renderer":"uniform",{setting}}}"#
        );
        let files: Files = &[
            ("app.contract", page.as_bytes()),
            ("app.json", app.as_bytes()),
        ];
        let found = run("exact check windows", files).0.findings;
        let found: Vec<_> = found.iter().map(|f| f.message.as_str()).collect();
        assert_eq!(found, [""; 0], "{setting}");
    }
}
