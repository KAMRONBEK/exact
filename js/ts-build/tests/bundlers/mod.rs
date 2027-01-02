//! What a bundle must have from either bundler. esbuild takes injected globals, aliases and maps
//! of its inputs as options. For Bun, the build writes them into the staged modules.
use exact_js_ts_build::{factory_esm, Factory, MapWriter, Tools};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const BUNDLERS: [&str; 2] = ["", "bun"];

fn tools_or_skip() -> Option<Tools> {
    let tools = super::resolve_tools_or_skip("both bundlers")?;
    if Command::new("bun").arg("--version").output().is_err() {
        eprintln!("SKIP both bundlers: no Bun on PATH");
        return None;
    }
    Some(tools)
}

fn write(root: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
}

/// The bundle of a session actor and its private map, or the refusal.
fn actor(app: &Path, bundler: &str) -> Result<(String, String), String> {
    let mut driver = Command::new(env!("CARGO_BIN_EXE_exact-ts-build"))
        .env("EXACT_TS_BUNDLER", bundler)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let request = serde_json::json!({
        "app_dir": app, "sources": ["session"], "dev": false, "skip_typecheck": false,
        "contract_dts": "export interface TypeScriptSources { session(): Promise<string> }",
        "actor": true, "source_map": true
    });
    let mut input = driver.stdin.take().unwrap();
    input.write_all(request.to_string().as_bytes()).unwrap();
    drop(input);
    let output = driver.wait_with_output().unwrap().stdout;
    let result: Result<[Option<String>; 4], serde_json::Value> =
        serde_json::from_slice(&output).unwrap();
    let [js, _, _, map] = result.map_err(|error| error["message"].as_str().unwrap().to_owned())?;
    Ok((js.unwrap(), map.unwrap()))
}

/// Finds each word of the bundle through its map and expects it in the named original file.
fn find(js: &str, map: &str, originals: &[(&str, &str, &str)]) {
    let script = r#"
import { SourceMap } from "node:module";
const [js, map, originals] = process.argv.slice(1);
const place = (text, at) => {
  const lines = text.slice(0, at).split("\n");
  return [lines.length - 1, lines.at(-1).length];
};
for (const [word, file, text] of JSON.parse(originals)) {
  const found = new SourceMap(JSON.parse(map)).findEntry(...place(js, js.indexOf(word)));
  const got = [found.originalSource, found.originalLine, found.originalColumn];
  const want = [file, ...place(text, text.indexOf(word) - 1)];
  if (!js.includes(word) || String(got) !== String(want)) throw new Error(`${word}: ${got}, not ${want}`);
}"#;
    let originals = serde_json::json!(originals).to_string();
    let run = Command::new("bun")
        .args(["-e", script, js, map, &originals])
        .output()
        .unwrap();
    let why = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{why}\n{js}");
}

#[test]
fn an_actor_gets_its_globals_and_its_reader() {
    if tools_or_skip().is_none() {
        return;
    }
    let entry = r#"import { later } from "later"; import { fetch } from "exact:fetch"; const said = "in the entry";
export const grants = "net.fetch https://api.example.test";
declare const clearInterval: (id: unknown) => void;
export async function session(): Promise<string> {
  const { body } = await fetch("https://api.example.test/run");
  const decoder = new TextDecoder();
  for await (const part of body) await later(decoder.decode(part, { stream: true }));
  clearInterval(1);
  { const setInterval = (word: string) => word; setInterval("of the app"); }
  return said;
}
"#;
    // A minified package has all its code beside the binding of the global.
    let package = r#"export function later(w){if(w==="in the package")return;return new Promise(function(done){setTimeout(done,1,w)})}"#;
    let app = tempfile::tempdir().unwrap();
    write(
        app.path(),
        &[
            ("app.ts", entry),
            ("node_modules/later/index.js", package),
            (
                "node_modules/later/index.d.ts",
                "export function later(word: string): Promise<unknown>;",
            ),
            (
                "node_modules/later/package.json",
                r#"{"name":"later","type":"module","main":"index.js","types":"index.d.ts"}"#,
            ),
        ],
    );
    for bundler in BUNDLERS {
        let (js, map) = actor(app.path(), bundler).unwrap_or_else(|e| panic!("{bundler}: {e}"));
        for kept in ["startTimeout", "readBody", "StreamingDecoder"] {
            assert!(js.contains(kept), "{bundler}: missing {kept}\n{js}");
        }
        // The app's own function of that name hides the global, and nothing opens a socket.
        for dropped in ["startInterval", "bufferedAmount"] {
            assert!(!js.contains(dropped), "{bundler}: {dropped}\n{js}");
        }
        let originals = [
            ("in the entry", "app.ts", entry),
            ("in the package", "node_modules/later/index.js", package),
        ];
        find(&js, &map, &originals);
    }
}

#[test]
fn a_native_bundle_takes_no_browser_entry_and_no_module_of_node() {
    if tools_or_skip().is_none() {
        return;
    }
    let app = tempfile::tempdir().unwrap();
    let entry =
        "import { word } from \"choice\";\nexport async function session() { return word; }\n";
    let package = |name: &str| format!("export const word: string = \"{name}\";\n");
    write(
        app.path(),
        &[
            ("app.ts", entry),
            (
                "node_modules/choice/package.json",
                r#"{"exports":{".":{"browser":"./browser.ts","default":"./default.ts"}},"browser":"./browser.ts"}"#,
            ),
            ("node_modules/choice/browser.ts", &package("browser")),
            ("node_modules/choice/default.ts", &package("default")),
        ],
    );
    for bundler in BUNDLERS {
        let (js, _) = actor(app.path(), bundler).unwrap();
        assert!(js.contains("\"default\""), "{bundler}: {js}");
    }
    for module in ["node:path", "path", "fs"] {
        let entry = format!(
            "// @ts-ignore\nimport * as node from \"{module}\";\nexport async function session() {{ return String(node); }}\n"
        );
        write(app.path(), &[("app.ts", &entry)]);
        for bundler in BUNDLERS {
            let error = actor(app.path(), bundler).unwrap_err();
            let named = format!("Could not resolve \"{module}\"");
            assert!(error.contains(&named), "{bundler}: {error}");
        }
    }
}

#[test]
fn a_package_entry_that_the_bundle_leaves_out_stops_nothing() {
    if tools_or_skip().is_none() {
        return;
    }
    let entry =
        "import { word } from \"choice\";\nexport async function session() { return word; }\n";
    let app = tempfile::tempdir().unwrap();
    write(
        app.path(),
        &[
            ("app.ts", entry),
            (
                "node_modules/choice/package.json",
                r#"{"type":"module","exports":{"types":"./index.d.ts","browser":"./browser.js","default":"./default.js"}}"#,
            ),
            (
                "node_modules/choice/index.d.ts",
                "export const word: string;",
            ),
            // A type in JavaScript is a syntax error.
            (
                "node_modules/choice/browser.js",
                "export const word: string = setTimeout;\n",
            ),
            (
                "node_modules/choice/default.js",
                "export const word = \"default\";\n",
            ),
        ],
    );
    for bundler in BUNDLERS {
        let (js, _) = actor(app.path(), bundler).unwrap_or_else(|e| panic!("{bundler}: {e}"));
        assert!(js.contains("\"default\""), "{bundler}: {js}");
    }
}

#[test]
fn a_page_factory_has_the_places_of_its_modules() {
    let Some(tools) = tools_or_skip() else {
        return;
    };
    // The build wrote the first line. The rest is a copy of the app's file.
    let original = "export const word = \"in the page\";\nexport const wait = () => setTimeout(() => {}, 1);\n";
    let module = format!("const linked = 1;\n{original}");
    let bun = tools.clone().with_bundler(Path::new("bun")).unwrap();
    for tools in [&tools, &bun] {
        for factory in [Factory::Page, Factory::Login, Factory::Client] {
            let mut page = MapWriter::default();
            page.insert("const linked = 1;\n");
            page.copy(original);
            let link = "export * from './m1.mjs';\n";
            let mut entry = MapWriter::default();
            entry.copy(link);
            let mut maps = vec![entry.finish("entry.ts"), page.finish("page.ts")];
            let files = [("m0.mjs", link.as_bytes()), ("m1.mjs", module.as_bytes())];
            let js = factory_esm(tools, factory, "m0.mjs", files, Some(&mut maps)).unwrap();
            let js = String::from_utf8(js).unwrap();
            assert!(js.starts_with("export async function create(__exactLogin){"));
            assert_eq!(js.contains("@actor."), factory == Factory::Client, "{js}");
            let map = serde_json::json!(maps[0]).to_string();
            find(&js, &map, &[("in the page", "page.ts", original)]);
        }
    }
}

#[test]
fn a_commonjs_package_of_a_page_gets_the_timers_of_its_actor() {
    let Some(tools) = tools_or_skip() else {
        return;
    };
    let files = [
        (
            "m0.mjs",
            &b"import { later } from './later.cjs';\nexport const start = () => { later(); };\n"[..],
        ),
        (
            "later.cjs",
            b"'use strict'\nexports.later = () => { setTimeout(() => {}, 7); require('timer')(); };\n",
        ),
        (
            "node_modules/timer/index.js",
            b"'use strict'; // import in a comment\nmodule.exports = () => setTimeout(() => {}, 9);\n",
        ),
    ];
    let bun = tools.clone().with_bundler(Path::new("bun")).unwrap();
    for tools in [&tools, &bun] {
        let js = factory_esm(tools, Factory::Client, "m0.mjs", files, None).unwrap();
        let script = r#"
const { create } = await import("./page.mjs");
const calls = [];
const app = await create({ host: (...call) => calls.push(call.slice(0, 2).join(" ")) });
app.start();
process.stdout.write(calls.join());"#;
        assert_eq!(run_page(&js, script), "@actor.set 7,@actor.set 9");
    }
}

fn run_page(js: &[u8], script: &str) -> String {
    let page = tempfile::tempdir().unwrap();
    fs::write(page.path().join("page.mjs"), js).unwrap();
    let run = Command::new("bun")
        .args(["-e", script])
        .current_dir(page.path())
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    String::from_utf8(run.stdout).unwrap()
}

#[test]
fn a_local_module_maps_back_through_the_factory_and_the_linked_source() {
    let Some(tools) = tools_or_skip() else {
        return;
    };
    let app = tempfile::tempdir().unwrap();
    let start = r#"import { getInfo } from "@exact/device";
export async function countLetters(text"#;
    let annotation = ":\n  string";
    let end = r#") {
  if (!text) throw new Error("local failure");
  await getInfo();
  return text.length;
}
"#;
    let original = format!("{start}{annotation}{end}");
    let js = format!("{start}{end}");
    super::with_source(app.path(), &original, |req| {
        let mut map = MapWriter::default();
        map.copy(start);
        map.remove(annotation);
        map.copy(end);
        let input = map.finish("app.ts");
        let bun = tools.clone().with_bundler(Path::new("bun")).unwrap();
        for tools in [&tools, &bun] {
            let mut maps = vec![input.clone()];
            let bundle =
                exact_js_ts_build::bundle_local_esm(tools, &req, &[&js], Some(&mut maps), None)
                    .unwrap();
            let map = serde_json::json!(maps[0]).to_string();
            find(&bundle, &map, &[("local failure", "app.ts", &original)]);
        }
    });
}

#[test]
fn a_page_reads_storage_and_upload_progress() {
    let Some(tools) = tools_or_skip() else {
        return;
    };
    // The page keeps its own name beside the one that the build writes.
    let source = r#"import { uploadProgress } from 'exact:http';
const __exact_web_storage = 0;
export function countLetters(text: string) {
    return import.meta.storage.fs.directories.data.length + (uploadProgress()?.loaded ?? __exact_web_storage);
}"#;
    let bun = tools.clone().with_bundler(Path::new("bun")).unwrap();
    for tools in [&tools, &bun] {
        let answer = page_answer(tools, &[("app.ts", source)]).unwrap();
        assert_eq!(answer, "app:/data".len().to_string());
    }
}

/// The refusal of a page's bundle of `files`, for an app with the id `app_id`.
fn page_refusal(tools: &Tools, app_id: &str, files: &[(&str, &str)]) -> Option<String> {
    let app = tempfile::tempdir().unwrap();
    write(app.path(), files);
    super::with_source(app.path(), files[0].1, |req| {
        let none = Default::default();
        let (types, sources) = (req.contract_dts, req.expected_sources);
        let built = exact_js_ts_build::bundle_app_sources(
            tools,
            app.path(),
            app_id,
            &none,
            &Default::default(),
            types,
            sources,
            &[],
            &[],
            false,
            None,
            None,
            None,
            |_| {},
        );
        built.err().map(|error| error.to_string())
    })
}

#[test]
fn a_type_error_comes_before_what_the_bundler_refuses() {
    let Some(tools) = tools_or_skip() else {
        return;
    };
    let source = |count: &str| {
        format!("export function countLetters(text: string): number {{ import.meta.storage; return {count}; }}")
    };
    let bun = tools.clone().with_bundler(Path::new("bun")).unwrap();
    for tools in [&tools, &bun] {
        // The storage of a page needs an app id.
        let refusal = |count| page_refusal(tools, "", &[("app.ts", &source(count))]).unwrap();
        let (bundler, both) = (refusal("text.length"), refusal("text.size"));
        assert!(bundler.contains("Set app.id"), "{bundler}");
        assert!(both.contains("TS2339"), "{both}");
    }
}

#[cfg(unix)]
#[test]
fn bun_waits_for_the_checker_where_it_rewrites_a_source() {
    use std::os::unix::fs::PermissionsExt;
    let Some(tools) = tools_or_skip() else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let marker = dir.path().join("bundling");
    let script = |name: &str, text: String| {
        let path = dir.path().join(name);
        fs::write(&path, format!("#!/bin/sh\n{text}\n")).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
        path
    };
    let bun = tools.clone().with_bundler(Path::new("bun")).unwrap();
    let marker = marker.display();
    let bundler = script(
        "bun",
        format!(
            "touch '{marker}'; exec '{}' \"$@\"",
            bun.bundler().display()
        ),
    );
    // This fails if the bundler starts within half a second of the checker.
    let wait = format!("for i in 1 2 3 4 5; do [ -e '{marker}' ] && exit 1; sleep 0.1; done");
    let checker = script("tsc", wait);
    let tools = tools.with_bundler(&bundler).unwrap();
    let tools = tools.with_checker(&checker).unwrap();
    let source = "import fs from 'fs';\nexport function countLetters(text: string): number { return fs ? text.length : 0; }";
    let package = r#"{"browser":{"fs":false}}"#;
    let files = [("app.ts", source), ("package.json", package)];
    assert_eq!(page_refusal(&tools, "org.exact.page", &files), None);
}

/// What the page's bundle of an app answers to `countLetters("")`, or the refusal.
fn page_answer(tools: &Tools, files: &[(&str, &str)]) -> Result<String, String> {
    let app = tempfile::tempdir().unwrap();
    write(app.path(), files);
    super::with_source(app.path(), files[0].1, |req| {
        let files = exact_js_ts_build::bundle_app_sources(
            tools,
            app.path(),
            "org.exact.page",
            &Default::default(),
            &Default::default(),
            req.contract_dts,
            req.expected_sources,
            &[],
            &[],
            false,
            Some(Factory::Client),
            None,
            None,
            |_| {},
        )
        .map_err(|error| error.to_string())?;
        let script = r#"
const { create } = await import("./page.mjs");
const app = await create({});
process.stdout.write(String(app.countLetters("")));"#;
        Ok(run_page(&files["index.mjs"], script))
    })
}

#[test]
fn a_page_gets_an_empty_module_for_what_a_package_turns_off() {
    let Some(tools) = tools_or_skip() else {
        return;
    };
    let files = |browser: &'static str| {
        [
            (
                "app.ts",
                "import { count } from \"old\";\nimport { off } from \"nested/lib/index.js\";\nexport function countLetters(text: string): number { return count + off + text.length; }\n",
            ),
            ("node_modules/old/package.json", browser),
            ("node_modules/old/index.d.ts", "export const count: number;\n"),
            (
                "node_modules/old/index.js",
                "import fs, { readFile } from \"fs\";\nimport list from \"./list\";\nimport { size } from \"./size.cjs\";\n\
                 export const count = [fs.readFileSync, readFile, list.length].filter(x => x === undefined).length + size;\n",
            ),
            ("node_modules/old/list.js", "export default [];\n"),
            (
                "node_modules/old/size.cjs",
                "if (typeof window === \"undefined\") exports.size = 4; else exports.size = 5;\nexports.fs = require(\"fs\");\n",
            ),
            // The inner package.json has no `browser`, so the outer one holds. `..` is its `main`.
            (
                "node_modules/nested/package.json",
                r#"{"name":"nested","main":"./index.js","browser":{"fs":false,"./index.js":false}}"#,
            ),
            ("node_modules/nested/lib/index.d.ts", "export const off: number;\n"),
            ("node_modules/nested/index.js", "module.exports = \"on\";\n"),
            ("node_modules/nested/lib/package.json", r#"{"type":"module"}"#),
            (
                "node_modules/nested/lib/index.js",
                "import fs from \"fs\";\nimport own from \"..\";\nexport const off = JSON.stringify([fs, own]) === \"[{},{}]\" ? 10 : 0;\n",
            ),
        ]
    };
    let off = r#"{"name":"old","type":"module","main":"index.js","types":"index.d.ts","browser":{"fs":false,"./list.js":false}}"#;
    let on = r#"{"name":"old","type":"module","main":"index.js","types":"index.d.ts","browser":{"./list.js":false}}"#;
    let bun = tools.clone().with_bundler(Path::new("bun")).unwrap();
    for tools in [&tools, &bun] {
        assert_eq!(page_answer(tools, &files(off)).unwrap(), "17");
        // A module of Node that no entry turns off is still missing in a browser.
        let why = page_answer(tools, &files(on)).unwrap_err();
        assert!(why.contains("Could not resolve \"fs\""), "{why}");
    }
}

#[test]
fn a_file_that_is_half_commonjs_is_refused() {
    let Some(tools) = tools_or_skip() else {
        return;
    };
    let app = |store: &'static str| {
        [
            (
                "app.ts",
                "import { size } from \"./store.js\";\nexport function countLetters(text: string): number { return size() + text.length; }\n",
            ),
            ("store.js", store),
            ("store.d.ts", "export function size(): number;\n"),
        ]
    };
    let bun = tools.clone().with_bundler(Path::new("bun")).unwrap();
    for tools in [&tools, &bun] {
        for store in [
            "const size = () => import.meta.storage.fs.directories.data.length;\nmodule.exports = { size };\n",
            "const size = () => import.meta.storage.fs.directories.data.length;\nexports.size = size;\n",
        ] {
            let why = page_answer(tools, &app(store)).unwrap_err();
            assert!(why.contains("store.js:2:1: ") && why.contains("`export`"), "{why}");
        }
        // A library can look for CommonJS without the need for it, and `module` can be another name.
        for store in [
            "export const size = () => import.meta.storage.fs.directories.data.length;\n\
             if (typeof module !== \"undefined\") module.exports = { size };\n",
            "export const size = () => import.meta.storage.fs.directories.data.length;\n\
             try { module.exports = { size }; } catch {}\n",
            "export const size = () => import.meta.storage.fs.directories.data.length;\n\
             export const hot = () => module.hot; // exports\n",
        ] {
            assert_eq!(page_answer(tools, &app(store)).unwrap(), "9");
        }
    }
}

#[test]
fn a_page_preloads_only_the_files_of_the_named_lazy_import() {
    let Some(tools) = tools_or_skip() else {
        return;
    };
    let app = tempfile::tempdir().unwrap();
    let source = r#"import { size } from "./size";
export async function countLetters(text: string) {
  const { panel } = await import("./parts/panel");
  return text.length + size + panel();
}
export const other = () => import("./other");
"#;
    write(
        app.path(),
        &[
            ("app.ts", source),
            // The bundlers remove `unused`, and list its import().
            (
                "size.ts",
                "export const size = [...'SIZE'].length;\nexport const unused = () => import(\"./gone\");\n",
            ),
            ("gone.ts", "export const gone = 'GONE';\n"),
            (
                "parts/panel.ts",
                "import { size } from \"../size\";\nimport { word } from \"./word\";\nexport const panel = () => size + word.length;\nexport const more = () => import(\"./more\");\nObject.assign(globalThis, { more });\n",
            ),
            ("parts/word.ts", "export const word = [...'WORD'].join('-');\n"),
            (
                "parts/more.ts",
                "import { word } from \"./word\";\nexport const more = word + 'MORE';\n",
            ),
            (
                "other.ts",
                "import { word } from \"./parts/word\";\nexport const other = word + 'OTHER';\n",
            ),
        ],
    );
    let bun = tools.clone().with_bundler(Path::new("bun")).unwrap();
    // A development session keeps its last bundle.
    let mut cache = exact_js_ts_build::AppBundleCache::default();
    super::with_source(app.path(), source, |req| {
        for tools in [&tools, &bun] {
            let mut bundle = |preload: &[&str], factory| {
                exact_js_ts_build::bundle_app_sources(
                    tools,
                    app.path(),
                    "org.exact.page",
                    &Default::default(),
                    &Default::default(),
                    req.contract_dts,
                    req.expected_sources,
                    &["other"],
                    &preload
                        .iter()
                        .map(|name| name.to_string())
                        .collect::<Vec<_>>(),
                    false,
                    factory,
                    None,
                    Some(&mut cache),
                    |_| {},
                )
                .map_err(|error| error.to_string())
            };
            let plain = bundle(&[], None).unwrap();
            // The text of the files that the end of the entry asks for.
            let mut asked = |import: &str| {
                let mut files = bundle(&[import], None).unwrap();
                let entry = files.remove("index.mjs").unwrap();
                let end = entry.strip_prefix(&*plain["index.mjs"]).unwrap();
                let end = std::str::from_utf8(end).unwrap().to_owned();
                assert!(end.contains("modulepreload"), "{end}");
                let mut same = plain.clone();
                same.remove("index.mjs");
                assert_eq!(files, same, "the other files keep their bytes");
                let asked = files.iter().filter(|(name, _)| end.contains(&**name));
                asked
                    .map(|(_, text)| String::from_utf8_lossy(text))
                    .collect::<String>()
            };
            let has = |text: &str, marks: [bool; 4]| {
                for (mark, expected) in ["SIZE", "WORD", "MORE", "OTHER"].iter().zip(marks) {
                    assert_eq!(text.contains(mark), expected, "{mark} in {text}");
                }
            };
            // The page has the file with SIZE already, as its entry imports it.
            has(&asked("./parts/panel"), [false, true, false, false]);
            has(&asked("./parts/panel.ts"), [false, true, false, false]);
            has(&asked("./parts/more"), [false, true, true, false]);

            for name in ["./panel", "./gone"] {
                let error = bundle(&[name], None).unwrap_err();
                let lazy = "are \"./other\", \"./parts/more\", \"./parts/panel\"";
                assert!(
                    error.contains(&format!("{name:?}")) && error.contains(lazy),
                    "{error}"
                );
            }
            let error = bundle(&["./other"], Some(Factory::Client)).unwrap_err();
            assert!(error.contains("`dataActor`"), "{error}");
        }
    });
}

#[test]
fn package_conditions_select_the_checked_page_source() {
    let Some(tools) = super::resolve_tools_or_skip("page imports") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    write(app, &[
        ("app.json", r#"{"app":{"name":"Browser","id":"example.browser"},"modules":["app-sources"]}"#),
        ("package.json", r##"{"type":"module","imports":{"#label":{"browser":"./web.ts","default":"./fallback.ts"}}}"##),
        ("app.contract", "component App:\n  resource label = title() as shape string\n  view:\n    text label\n"),
    ]);
    let (types, sources) = super::compile_contract_seam(&app.join("app.contract"));
    let mut cache = Default::default();
    let mut page = |import: &str, web: &str, default: &str| {
        write(app, &[
            ("app.ts", &format!("import {{label}} from '{import}'; export async function title(): Promise<string> {{return label()}}")),
            ("web.ts", &format!("export function label(): string {{return {web}}}")),
            ("fallback.ts", &format!("export function label(): string {{return {default}}}")),
        ]);
        exact_js_ts_build::bundle_app_sources(
            &tools,
            app,
            "example.browser",
            &Default::default(),
            &Default::default(),
            &types,
            &sources,
            &[],
            &[],
            false,
            None,
            None,
            Some(&mut cache),
            |_| {},
        )
        .map(|files| String::from_utf8(files["index.mjs"].clone()).unwrap())
    };
    for (import, web, fallback, valid) in [
        ("#label", "'browser-string'", "'fallback-string'", true),
        ("#label", "123", "'fallback-string'", false),
        ("#label", "'browser-string'", "123", true),
        ("./web", "123", "'fallback-string'", false),
    ] {
        let result = page(import, web, fallback);
        if valid {
            let js = result.unwrap();
            assert!(
                js.contains("browser-string") && !js.contains("fallback-string"),
                "{js}"
            );
        } else {
            let error = result.unwrap_err().message;
            assert!(
                error.contains("web.ts(") && error.contains("TS2322") && error.contains("browser"),
                "{error}"
            );
        }
    }
}

#[test]
fn package_conditions_distinguish_page_handlers_from_native_calls() {
    let Some(tools) = super::resolve_tools_or_skip("handler exports") else {
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    write(
        app,
        &[
            (
                "app.ts",
                "import {word} from 'choice'; export async function session() {return word}",
            ),
            (
                "node_modules/choice/package.json",
                r#"{"exports":{"worker":"./bad.ts","node":"./bad.ts","browser":"./web.ts","import":"./native.ts","default":"./bad.ts"}}"#,
            ),
            (
                "node_modules/choice/bad.ts",
                "export const word: string = 123",
            ),
            (
                "node_modules/choice/web.ts",
                "export const word: string = 'page-word'",
            ),
            (
                "node_modules/choice/native.ts",
                "export const word: string = 123",
            ),
        ],
    );
    let files = exact_js_ts_build::bundle_app_sources(
        &tools,
        app,
        "example.browser",
        &Default::default(),
        &Default::default(),
        "export interface TypeScriptSources {}",
        &[],
        &["session"],
        &[],
        false,
        None,
        None,
        None,
        |_| {},
    )
    .unwrap();
    assert!(std::str::from_utf8(&files["index.mjs"])
        .unwrap()
        .contains("page-word"));
    let error = actor(app, if super::bundles_with_bun() { "bun" } else { "" }).unwrap_err();
    assert!(
        error.contains("native.ts(")
            && error.contains("TS2322")
            && error.contains("native TypeScript"),
        "{error}"
    );
}
