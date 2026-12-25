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
        ("", DECLARED, &[][..], PROVIDER),
        ("", DECLARED, &[PROVIDER, second], "is one lib.rs"),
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

/// Every such call would fail.
#[test]
fn seeded_windows_refuses_a_module_call_from_typescript() {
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
    assert!(
        module.0 == 1 && module.1.contains("a native module from app.ts"),
        "{module:?}"
    );
}
