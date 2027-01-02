//! What splits a client shell, what keeps it whole and what its report says.
use super::*;

/// `local_routes` in a shell, with lines before the component, in its actions and in its view.
fn shell_with(app: &tempfile::TempDir, manifest: Value, parts: [&str; 3]) {
    let [top, action, view] = parts;
    let path = app.path().join("app.contract");
    let source = std::fs::read_to_string(&path).unwrap();
    let source = source
        .replace("component App:\n", &format!("{top}component App:\n"))
        .replace("  view:\n", &format!("{action}  view:\n"))
        .replace(
            "      button \"Next\"",
            &format!("{view}      button \"Next\""),
        );
    std::fs::write(path, source).unwrap();
    let path = app.path().join("app.json");
    let mut json: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    let extra = manifest.as_object().unwrap().clone();
    json.as_object_mut().unwrap().extend(extra);
    std::fs::write(path, json.to_string()).unwrap();
}

const OUT: &str = "type Out = { value: number }\n";
const TWICE: &str = "  resource out = twice(count) as shape Out else empty()\n";
const SEND: &str = "  mutation out as shape Out\n  action ask:\n    send out = twice(count)\n";
const TWICE_TS: &str = "export function twice(n: number): { value: number } { return { value: ";

/// Each of these keeps a page with documents of its own whole.
#[test]
fn a_client_shell_splits_with_a_press_command_a_mode_media_motion_or_a_module() {
    use serde_json::json;
    let forma = "forma pins\n\naxes\n  density = roomy | compact\n\ntheme\n  space = 4px\n    when density=roomy: 8px\n";
    let twice = format!("{TWICE_TS}n * 2 }}; }}\n");
    let gesture = "      column width=300 height=64 gesture=\"swipe(both, knee=64, commit=110)\" swipeleft=left\n";
    let copy = "  action copy:\n    copyText(\"copied\")\n";
    let cases = [
        (
            "focus",
            json!({}),
            [
                "",
                "  action find:\n    focus(\"q\")\n",
                "      input id=\"q\" aria-label=\"Q\"\n      button \"Find\" press=find\n",
            ],
            None,
        ),
        (
            "copy",
            json!({"grants": ["clipboard.write"]}),
            ["", copy, "      button \"Copy\" press=copy\n"],
            None,
        ),
        (
            "mode",
            json!({}),
            [
                "",
                "  action pack:\n    setMode(\"density\", \"compact\")\n",
                "      button \"Pack\" press=pack\n",
            ],
            Some(("app.forma", forma)),
        ),
        (
            "media",
            json!({}),
            ["", "", "      audio src=\"assets/a.mp3\" paused=true\n"],
            Some(("assets/a.mp3", "ID3")),
        ),
        (
            "motion",
            json!({}),
            ["", "  action left:\n    count = 0\n", gesture],
            None,
        ),
        (
            "module",
            json!({"modules": ["app-sources"]}),
            [OUT, TWICE, "      text out.value.toString()\n"],
            Some(("app.ts", twice.as_str())),
        ),
        (
            "module press",
            json!({"modules": ["app-sources"]}),
            [OUT, SEND, "      button \"Twice\" press=ask\n"],
            Some(("app.ts", twice.as_str())),
        ),
    ];
    for (name, manifest, parts, file) in cases {
        let app = local_routes(true, 48);
        shell_with(&app, manifest, parts);
        if let Some((path, body)) = file {
            let path = app.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, body).unwrap();
        }
        let dir = app.path().to_str().unwrap();
        let (result, temp) = publish(dir, ColdEntries::Automatic, Default::default());
        assert_eq!(result.exit_code, 0, "{name}: {:?}", result.findings);
        let pages: Vec<String> = (1..8).map(|i| format!("page{i}")).collect();
        assert_eq!(
            result.result["route_loading"],
            json!({"separate": pages}),
            "{name}"
        );
        let regions = &result.result["regions"];
        let runtime = regions["continuation"].as_str().unwrap();
        let runtime = std::fs::read_to_string(site(&temp).join(&runtime[1..])).unwrap();
        assert!(!runtime.contains("Screen "), "{name}");
        // Only an app with such a press checks the presses it replays.
        let checks = matches!(name, "focus" | "copy" | "module press");
        assert_eq!(runtime.contains("!late(n)"), checks, "{name}");
        // Only a gesture program needs Wasm.
        let policy = regions["policies"]["index.html"].as_str().unwrap();
        assert_eq!(
            policy.contains("wasm-unsafe-eval"),
            name == "motion",
            "{name}"
        );
    }
}

/// A test of the route can go through a derive or wait for the state as well.
#[test]
fn a_client_shell_splits_the_views_of_derived_and_joined_tests() {
    let shell = |lines: &str, test: &str| {
        let app = local_routes(true, 48);
        shell_with(&app, serde_json::json!({}), ["", lines, ""]);
        let path = app.path().join("app.contract");
        let mut source = std::fs::read_to_string(&path).unwrap();
        for i in 1..8 {
            let direct = format!("if top(nav).name == \"page{i}\":");
            source = source.replace(
                &direct,
                &format!("if {}:", test.replace('#', &i.to_string())),
            );
        }
        std::fs::write(path, source).unwrap();
        app
    };
    let shown: String = (1..8)
        .map(|i| format!("  derive shown{i} = page == \"page{i}\" && wide\n"))
        .collect();
    let page = "  derive entry = top(nav)\n  derive page = entry.name\n";
    for (lines, test) in [
        ("  derive page = top(nav).name\n", "page == \"page#\""),
        (page, "page == \"page#\""),
        ("", "top(nav).name == \"page#\" && !open"),
        ("", "open && top(nav).name == \"page#\""),
        ("", "open ? false : top(nav).name.endsWith(\"e#\")"),
        ("", "\"page#x\".startsWith(top(nav).name) && !open"),
        (
            &format!("  derive page = top(nav).name\n  derive wide = !open\n{shown}"),
            "shown#",
        ),
    ] {
        let app = shell(&format!("  state open = false\n{lines}"), test);
        let (regions, files) = published(app.path(), Default::default());
        let read = |url: &str| std::str::from_utf8(&files[Path::new(url)]).unwrap();
        assert!(!regions.is_null(), "{test}");
        let runtime = read(&regions["continuation"].as_str().unwrap()[1..]);
        assert!(
            !read("index.html").contains("Screen ") && !runtime.contains("Screen "),
            "{test}"
        );
        for i in 1..8 {
            let view = regions["templates"][format!("page{i}")].as_str().unwrap();
            assert!(
                read(&view[1..]).contains(&format!("Screen {i} row 47")),
                "{test}"
            );
        }
    }
    // Each of these can pass on every route, so no route owns the view.
    for test in [
        "open || top(nav).name == \"page#\"",
        "open ? true : top(nav).name == \"page#\"",
        "top(nav).name != \"page#\" || count == #",
    ] {
        assert_cached_session(shell("  state open = false\n", test).path());
    }
}

/// The document asks for a view by its address only where no guard can refuse the page.
#[test]
fn a_client_shell_with_guards_splits_and_asks_only_for_views_no_guard_refuses() {
    let guarded = |rows, tail: &str| {
        let app = local_routes(true, rows);
        let path = app.path().join("app.contract");
        let mut source = std::fs::read_to_string(&path).unwrap();
        for i in 2..8 {
            let route = format!("  page{i} \"/page{i}\" render=client\n");
            let guard = format!("{route}    when count == 1 else redirect page1\n");
            source = source.replace(&route, &guard);
        }
        std::fs::write(&path, source.replace("count = 0\n", tail)).unwrap();
        app
    };
    let app = guarded(48, "count = 0 persist\n");
    let (regions, files) = published(app.path(), Default::default());
    let read = |url: &str| std::str::from_utf8(&files[Path::new(url)]).unwrap();
    let html = read("index.html");
    let runtime = read(&regions["continuation"].as_str().unwrap()[1..]);
    assert!(!html.contains("Screen ") && !runtime.contains("Screen "));
    // A start that is only asked for the views attaches no listener.
    let (asked, opens) = runtime
        .split_once(crate::routes::requests::OPENING)
        .unwrap();
    let listens = "addEventListener('storage'";
    assert!(asked.starts_with("regionLibrary.start=function(") && !asked.contains(listens));
    assert!(opens.contains(listens));
    let refusable: Vec<_> = (2..8).map(|i| format!("page{i}")).collect();
    let asks = serde_json::to_string(&refusable).unwrap();
    assert!(html.contains(&format!("if({asks}.includes(d.row.name))return[];")));
    for i in 1..8 {
        let view = regions["templates"][format!("page{i}")].as_str().unwrap();
        assert_eq!(read(&view[1..]).matches("Screen ").count(), 48);
    }
    // Without a view worth a fetch of its own the shell keeps its one script.
    assert_cached_session(guarded(1, "count = 0\n").path());
}

/// The sends that outlast the page deliver answers in turns. A start that is only asked for its views
/// would go on beside the real one, as the person who was signed in at that time.
#[test]
fn a_start_that_is_only_asked_for_views_opens_no_kept_sends() {
    let app = local_routes(true, 48);
    let path = app.path().join("app.contract");
    let source = std::fs::read_to_string(&path).unwrap();
    let source = source
        .replace(
            "  page2 \"/page2\" render=client\n",
            "  page2 \"/page2\" render=client\n    when count == 1 else redirect page1\n",
        )
        .replace(
            "component App:\n",
            r#"source post(text: string) -> string:
  origin serving
  url "/post/{operation}"
  method "POST"
  body json
  timeout 5000
component App:
  mutation posted as shape string
    keep 5m for "one"
"#,
        )
        .replace(
            "count = count + 1\n",
            "count = count + 1\n    send posted = post(\"now\")\n",
        );
    std::fs::write(&path, source).unwrap();
    let (regions, files) = published(app.path(), Default::default());
    let runtime = &files[Path::new(&regions["continuation"].as_str().unwrap()[1..])];
    let (asked, opens) = std::str::from_utf8(runtime)
        .unwrap()
        .split_once(crate::routes::requests::OPENING)
        .unwrap();
    assert!(!asked.contains("new KeptAdapter("));
    assert!(opens.contains("new KeptAdapter("));
}

/// A page draws the first page of its own tab, unless a loop shows all the tabs at once.
#[test]
fn a_client_shell_with_tabs_starts_with_the_tabs_that_it_draws() {
    let app = local_routes(true, 48);
    let path = app.path().join("app.contract");
    let source = std::fs::read_to_string(&path).unwrap();
    let source = source.replace("  home \"", "  tab home \"");
    let source = source.replace("  page1 \"", "  tab page1 \"");
    let drawn = r#"      for tab in nav.tabs key=tab.name:
        column ROLE:
          for e in tab.stack key=e.id:
            column:
"#;
    for (loops, role, roots) in [
        (false, "", false),
        (true, r#"role="tabpanel""#, false),
        (true, "gap=1", true),
    ] {
        let mut source = source.clone();
        if loops {
            let at = source.find("      if top(nav).name").unwrap();
            let views = source.split_off(at).replace("top(nav).name", "e.name");
            let views = views.lines().map(|line| format!("        {line}\n"));
            source.push_str(&drawn.replace("ROLE", role));
            source.extend(views);
        }
        std::fs::write(&path, source).unwrap();
        let (regions, files) = published(app.path(), Default::default());
        assert!(regions["client_shell"] == true, "{role}");
        let html = std::str::from_utf8(&files[Path::new("index.html")]).unwrap();
        assert_eq!(html.contains(r#"names.push("page1");"#), roots, "{role}");
    }
}

/// A peer opens without the first screen of its tab, so the shell does not ask for that view.
#[test]
fn a_client_shell_starts_a_peer_without_the_view_of_its_tab() {
    let app = local_routes(true, 48);
    let path = app.path().join("app.contract");
    let source = std::fs::read_to_string(&path).unwrap();
    let source = source
        .replace("  home \"", "  tab home \"")
        .replace(
            "  page1 \"/page1\" render=client\n",
            "  tab page1 \"/page1\" render=client:\n",
        )
        .replace(
            "  page2 \"/page2\" render=client\n",
            "    page2 \"/page2\" peer render=client:\n",
        )
        .replace("  page3 \"/page3\"", "      page3 \"/page3\"")
        .replace("  page4 \"/page4\"", "    page4 \"/page4\"");
    let at = source.find("      if top(nav).name").unwrap();
    let (head, views) = source.split_at(at);
    let views = views.replace("top(nav).name", "e.name");
    let views = views.lines().map(|line| format!("    {line}\n"));
    let views: String = views.collect();
    let stack = "      for e in stack(nav) key=e.id:\n        column:\n";
    std::fs::write(&path, format!("{head}{stack}{views}")).unwrap();
    let (regions, files) = published(app.path(), Default::default());
    assert!(regions["client_shell"] == true);
    let html = std::str::from_utf8(&files[Path::new("index.html")]).unwrap();
    let from = html.find("const codec=").unwrap();
    let to = html.find("return names};").unwrap() + "return names};".len();
    let js = format!(
        "let location;const document={{currentScript:{{parentElement:{{}}}}}};{}\nconst at=pathname=>(location={{pathname,search:''}},opening());\n\
         require('node:assert/strict').deepEqual(['/page1','/page2','/page3','/page4'].map(at),\
         [['page1'],['page2'],['page3','page2'],['page4','page1']])",
        &html[from..to]
    );
    let run = std::process::Command::new("node")
        .args(["-e", &js])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
}

/// The compiler writes a `notfound` route for an app that draws its stack. The report lists only
/// the routes of the author.
#[test]
fn a_client_shell_leaves_out_the_notfound_route_that_the_compiler_wrote() {
    let mut source = String::from(
        r#"component App:
  action visit(url: string):
    nav = push(nav, url)
  view:
    main navigationKey=top(nav).id.toString():
      for e in stack(nav) key=e.id:
        column navigationKey=e.id.toString():
          button "Next" press=visit("/page1")
"#,
    );
    let pages: Vec<String> = (1..8).map(|i| format!("page{i}")).collect();
    for page in &pages {
        source.push_str(&format!("          if e.name == \"{page}\":\n"));
        for row in 0..48 {
            source.push_str(&format!("            text \"Screen {page} row {row}\"\n"));
        }
    }
    let app = local_app(true, &source);
    let dir = app.path().to_str().unwrap();
    let (result, _temp) = publish(dir, ColdEntries::Automatic, Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    let result = &result.result;
    assert!(result["regions"]["templates"]["notfound"].is_string());
    let separate = &result["route_loading"]["separate"];
    assert_eq!(separate, &serde_json::json!(pages));
}

/// The other operation of each package, or the package beside `app.ts`, needs a press.
#[test]
fn a_held_press_waits_only_for_the_operation_it_calls() {
    use serde_json::json;
    let twice = format!("{TWICE_TS}n * 2 }}; }}\n");
    let files = [
        (
            "modules/bell/module.contract",
            "module:\n  async tune() -> unit\n  present ring() -> unit\n",
        ),
        (
            "modules/bell/web/index.mjs",
            "export async function tune() {}\nexport async function ring() {}\n",
        ),
        ("app.ts", &twice),
    ];
    let send = "    send out = twice(count)\n";
    for (press, late) in [
        ("    tune()\n", false),
        ("    ring()\n", true),
        (send, false),
    ] {
        let app = local_routes(true, 48);
        let top = format!("use tune, ring from \"local/bell\"\n{OUT}");
        let action = format!("  mutation out as shape Out\n  action near(on: bool):\n    ring()\n  action act:\n{press}");
        let button = "      button \"Act\" press=act\n      text \"Near\" hover=near\n";
        shell_with(
            &app,
            json!({"packages": ["local/bell"]}),
            [&top, &action, button],
        );
        for (path, text) in files {
            let path = app.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let dir = app.path().to_str().unwrap();
        let (result, temp) = publish(dir, ColdEntries::Automatic, Default::default());
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        let runtime = result.result["regions"]["continuation"].as_str().unwrap();
        let runtime = std::fs::read_to_string(site(&temp).join(&runtime[1..])).unwrap();
        assert_eq!(runtime.contains("!late(n)"), late, "{press}");
    }
}

#[test]
fn a_whole_client_shell_names_its_reasons() {
    use serde_json::json;
    let wasm = format!("{TWICE_TS}typeof WebAssembly === \"object\" ? n : 0 }}; }}\n");
    let module = local_routes(true, 48);
    let parts = [OUT, TWICE, "      text out.value.toString()\n"];
    shell_with(&module, json!({"modules": ["app-sources"]}), parts);
    std::fs::write(module.path().join("app.ts"), wasm).unwrap();
    for (app, why) in [
        (module, crate::route_loading::MODULE_POLICY),
        (local_routes(true, 1), crate::route_loading::OWN_VIEW),
    ] {
        let dir = app.path().to_str().unwrap();
        let (result, _temp) = publish(dir, ColdEntries::Automatic, Default::default());
        assert!(result.result["regions"].is_null(), "{why}");
        let loading = &result.result["route_loading"];
        assert_eq!(loading["blocked_by"], json!([why]));
    }
}

/// The policy of a split page admits the worker of the app's Rust sources and no other.
#[test]
fn a_client_shell_splits_beside_rust_sources() {
    use serde_json::json;
    let app = local_routes(true, 48);
    let parts = [OUT, TWICE, "      text out.value.toString()\n"];
    let rust = json!({"module": {"package": "answers"}});
    shell_with(
        &app,
        json!({"modules": ["app-sources"], "rust": rust}),
        parts,
    );
    let logic = app.path().join("logic");
    std::fs::create_dir_all(logic.join("src")).unwrap();
    let manifest = "[workspace]\n[package]\nname = \"answers\"\nedition = \"2021\"\n[lib]\ncrate-type = [\"cdylib\"]\n";
    std::fs::write(logic.join("Cargo.toml"), manifest).unwrap();
    std::fs::write(logic.join("src/lib.rs"), "").unwrap();
    let helper = "export const start = () => new Worker('/own.js');";
    std::fs::write(app.path().join("helper.ts"), helper).unwrap();
    for (code, whole) in [
        ("export {}", false),
        (
            "export const own = new Worker('/own.js'); own.onerror = null;",
            true,
        ),
        // The bundler puts the helper in a file of its own.
        ("export const own = () => import('./helper')", true),
    ] {
        std::fs::write(app.path().join("app.ts"), code).unwrap();
        let dir = app.path().to_str().unwrap();
        let (result, _temp) = publish(dir, ColdEntries::Automatic, Default::default());
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        assert_eq!(result.result["regions"].is_null(), whole);
        if whole {
            let why = json!([crate::route_loading::MODULE_POLICY]);
            assert_eq!(result.result["route_loading"]["blocked_by"], why);
        }
    }
}

/// The policy of the split page would refuse the provider's code.
#[test]
fn a_client_shell_stays_whole_for_a_provider_that_evaluates_text() {
    use serde_json::json;
    let ring = "  action ring:\n    call()\n";
    let button = "      button \"Ring\" press=ring\n";
    let write = |app: &tempfile::TempDir, path: &str, text: &str| {
        let path = app.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let code = "document.title = new Function('return `rung`')();";
    let local = local_routes(true, 48);
    let call = "use call from \"local/bell\"\n";
    shell_with(
        &local,
        json!({"packages": ["local/bell"]}),
        [call, ring, button],
    );
    let declaration = "module:\n  present call() -> unit\n";
    write(&local, "modules/bell/module.contract", declaration);
    let provider = format!("export async function call() {{ {code} }}\n");
    write(&local, "modules/bell/web/index.mjs", &provider);
    let installed = local_routes(true, 48);
    let call = "use call from \"bell\"\n";
    shell_with(
        &installed,
        json!({"packages": ["bell"]}),
        [call, ring, button],
    );
    let names = json!([{"send": "call", "answers": null}]);
    let web = json!({"kind": "implementation", "implements": "bell@1.x", "targets": ["web"],
        "names": names, "sources": {"javascript": ["index.js"]}});
    for (name, exact) in [
        (
            "bell",
            json!({"kind": "interface", "name": "bell", "names": names}),
        ),
        ("bell-web", web),
    ] {
        let package = json!({"name": name, "version": "1.0.0", "exports": "./exact.json"});
        let at = |file: &str| format!("node_modules/{name}/{file}");
        write(&installed, &at("package.json"), &package.to_string());
        write(&installed, &at("exact.json"), &exact.to_string());
    }
    let needs = json!({"dependencies": {"bell": "1.0.0", "bell-web": "1.0.0"}});
    write(&installed, "package.json", &needs.to_string());
    let provider =
        format!("export const implementation = () => ({{ async call() {{ {code} }} }});\n");
    write(&installed, "node_modules/bell-web/index.js", &provider);
    for app in [local, installed] {
        let dir = app.path().to_str().unwrap();
        let (result, _temp) = publish(dir, ColdEntries::Automatic, Default::default());
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        assert!(result.result["regions"].is_null());
        let why = json!([crate::route_loading::MODULE_POLICY]);
        assert_eq!(result.result["route_loading"]["blocked_by"], why);
    }
}

#[test]
fn a_client_shell_with_one_route_has_no_route_loading_result() {
    let app = tempfile::tempdir().unwrap();
    let manifest =
        r#"{"app":{"id":"test.one.route","name":"One"},"web_routes":{"client_shell":true}}"#;
    std::fs::write(app.path().join("app.json"), manifest).unwrap();
    let source = "routes nav:\n  home \"/\" render=client\ncomponent App:\n  state on = false\n  action flip:\n    on = !on\n  view:\n    button top(nav).name press=flip\n";
    std::fs::write(app.path().join("app.contract"), source).unwrap();
    let dir = app.path().to_str().unwrap();
    let (result, _temp) = publish(dir, ColdEntries::Automatic, Default::default());
    assert_eq!(result.exit_code, 0, "{:?}", result.findings);
    assert!(result.result["route_loading"].is_null());
}

/// A document per route keeps its provider in the page's own script, or splits when the policy of
/// the split page admits the provider's code.
#[test]
fn documents_per_route_split_with_a_provider_that_their_policy_admits() {
    use serde_json::json;
    for (code, whole) in [
        ("'rung'", false),
        ("new Function('return `rung`')()", true),
        ("eval('`rung`')", true),
        (
            "String(await WebAssembly.compile(new Uint8Array([0, 97, 115, 109, 1, 0, 0, 0])))",
            true,
        ),
        ("String(new Worker('data:,'))", true),
    ] {
        let app = local_routes(false, 48);
        let parts = [
            "use ring, Bell from \"local/bell\"\n",
            "  mutation bell as shape Bell\n  action press:\n    send bell = ring()\n",
            "      button \"Ring\" press=press\n",
        ];
        shell_with(&app, json!({"packages": ["local/bell"]}), parts);
        let module = app.path().join("modules/bell");
        std::fs::create_dir_all(module.join("web")).unwrap();
        let declaration = "type Bell = {\n  sound: string,\n}\n\nmodule:\n  async ring() -> Bell\n";
        std::fs::write(module.join("module.contract"), declaration).unwrap();
        let provider = format!("export async function ring() {{ return {{ sound: {code} }}; }}\n");
        std::fs::write(module.join("web/index.mjs"), provider).unwrap();
        let dir = app.path().to_str().unwrap();
        let (result, _temp) = publish(dir, ColdEntries::Automatic, Default::default());
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        assert_eq!(result.result["regions"].is_null(), whole, "{code}");
        if whole {
            let why = json!([crate::route_loading::MODULE_POLICY]);
            assert_eq!(result.result["route_loading"]["blocked_by"], why);
        }
    }
}

/// A document per route keeps the sign-in on each page's first script, and the build names what the
/// app signs in with.
#[test]
fn documents_per_route_name_the_sign_in_that_keeps_them_whole() {
    use serde_json::{json, Value};
    let manifest = include_str!("../../../tests/auth-cookie/app.json");
    let manifest: Value = serde_json::from_str(manifest).unwrap();
    let cookie = manifest["auth"].clone();
    let at = |path: &str| format!("https://account.example{path}");
    let mut browser = cookie.clone();
    browser["web"] = json!({"kind": "oauth2-pkce", "origin": at(""), "clientId": "web"});
    for (key, path) in [
        ("issuer", ""),
        ("authorizationEndpoint", "/authorize"),
        ("tokenEndpoint", "/token"),
        ("userInfoEndpoint", "/userinfo"),
    ] {
        browser[key] = json!(at(path));
    }
    for (auth, why) in [
        (
            cookie,
            "Cookie sign-in needs every request on the page's first script",
        ),
        (
            browser,
            "Browser sign-in needs its worker on the page's first script",
        ),
    ] {
        let app = local_routes(false, 48);
        let parts = [
            "type Account = { state: string, subject: string, error: string }\n",
            "  resource account = exactAccount() as shape Account\n",
            "      text account.state\n",
        ];
        shell_with(&app, json!({ "auth": auth }), parts);
        let dir = app.path().to_str().unwrap();
        let (result, _temp) = publish(dir, ColdEntries::Automatic, Default::default());
        assert_eq!(result.exit_code, 0, "{:?}", result.findings);
        assert_eq!(result.result["route_loading"]["blocked_by"][0], why);
    }
}

/// Routes that send the same request share one script. Each document still takes its URL reader
/// from its own launch script.
#[test]
fn routes_that_share_a_script_each_take_the_url_reader_from_their_launch() {
    let app = local_routes(true, 48);
    let source =
        "type Item = { id: string }\nsource feed() -> Item:\n  url \"https://api.example/feed\"\n";
    let read = "  resource item = feed() as shape Item else empty()\n";
    let parts = [source, read, "      text item.id\n"];
    let entries = serde_json::json!({"web_entries": ["/page1", "/page7"]});
    shell_with(&app, entries, parts);
    let published = |disable_activation_cache| {
        let work = PublicationWork {
            disable_activation_cache,
            ..Default::default()
        };
        published(app.path(), work).1
    };
    let (cached, uncached) = (published(false), published(true));
    let pages = (cached.iter()).map(|(path, page)| (path, String::from_utf8_lossy(page)));
    let documents: Vec<_> = pages
        .filter(|(_, page)| page.contains("<script data-exact-route-requests>"))
        .collect();
    assert_eq!(documents.len(), 3, "{:?}", cached.keys());
    let codec = "codec=document.currentScript.parentElement.exactLaunchScript.exactLaunch;";
    for (path, page) in documents {
        assert!(page.contains(codec), "{path:?}");
    }
    assert!(cached == uncached);
}
