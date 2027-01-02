//! How a page starts compiled app code of any size, and what it says when it cannot.

use super::*;

/// A module of more than 8 MB starts where the browser makes no instance of it at once, as
/// Chromium does on a page's main thread, and a module that cannot start says so.
#[test]
fn a_large_module_starts_and_one_that_cannot_start_is_in_the_console() {
    let temp = tempfile::tempdir().unwrap();
    let (app, out) = (temp.path().join("app"), temp.path().join("out"));
    write_app(
        &app,
        SIMPLE_MANIFEST,
        SIMPLE_CONTRACT,
        Some(SIMPLE_APP_RS),
        None,
    );
    let built = crate::build(&Build {
        app,
        out: out.clone(),
        development: true,
        fragment: None,
    });
    assert_eq!(built.verdict, Verdict::Pass, "{built:?}");
    let wasm = fs::read_dir(out.join("assets"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "wasm"))
        .unwrap();
    let small = fs::read(wasm).unwrap();
    // A custom section of 9 MB: its id, its size in LEB128 and its name `p`.
    let mut large = small.clone();
    let size = 9 << 20;
    large.extend([
        0,
        size as u8 | 0x80,
        (size >> 7) as u8 | 0x80,
        (size >> 14) as u8 | 0x80,
    ]);
    large.extend([(size >> 21) as u8, 1, b'p']);
    large.resize(large.len() + size - 2, 0);

    let mut entries = Vec::new();
    for (name, wasm) in [("small", small), ("large", large)] {
        let module = build_code_module(
            None,
            &contract::compile(SIMPLE_CONTRACT).unwrap(),
            &["greeting".into()],
            &["greeting".into()],
            CompiledCode::Plain(wasm),
            Turns::Inline,
            &FetchGrants::default(),
            false,
            name,
            name,
        )
        .unwrap();
        for (path, bytes) in &module.assets {
            fs::write(out.join(path), bytes).unwrap();
        }
        entries.push(out.join(&module.asset_path).to_string_lossy().into_owned());
    }
    let script = format!(
        r#"
import {{ readFileSync }} from 'node:fs';
import {{ fileURLToPath }} from 'node:url';
globalThis.fetch = async (url) =>
  new Response(readFileSync(fileURLToPath(url)), {{ headers: {{ 'content-type': 'application/wasm' }} }});
const [small, large] = {entries};
const said = [];
console.error = (...words) => said.push(words.join(' '));
const Instance = WebAssembly.Instance;
WebAssembly.Instance = function () {{ throw new RangeError('WebAssembly.Instance is disallowed'); }};
WebAssembly.Instance.prototype = Instance.prototype;
const first = await (await import(large)).greeting();
const quiet = said.length;
const refused = await (await import(small)).greeting().catch((e) => e.message);
console.log(JSON.stringify([first, quiet, refused, said]));
"#,
        entries = serde_json::to_string(&entries).unwrap(),
    );
    let output = crate::tests::run_js(&script);
    let got: serde_json::Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(got[0], "hello from rust", "{got}");
    assert_eq!(got[1], 0, "{got}");
    assert_eq!(got[2], "WebAssembly.Instance is disallowed", "{got}");
    let said = got[3][0].as_str().unwrap();
    assert!(
        said.contains("the compiled app code does not start"),
        "{got}"
    );
    assert!(said.contains("WebAssembly.Instance is disallowed"), "{got}");
}
