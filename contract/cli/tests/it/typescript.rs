//! The generated TypeScript seam follows the plan types.
//! @ref LLP 1027 D5 — a wrong-shaped answer is a build refusal.

use crate::folder::Folder;
use std::path::Path;
use std::process::Command;

fn cli(dir: &Path) -> impl Fn(&[&str]) -> std::process::Output + '_ {
    move |args| {
        Command::new(env!("CARGO_BIN_EXE_contract"))
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap()
    }
}

const CONTRACT: &str = r#"
type Item = {
  id: string,
  enabled: bool,
  scores: number[],
  child: string?,
}

component App:
  state query = ""
  resource items = search(query) as shape Item[]
  resource found = find(query) as shape Item?
  mutation outcome as shape Item refreshes items
  action save:
    send outcome = save(query, true)
  view:
    text `${items.length}`
"#;

/// The app interface of `storage.fs.compressImage` (LLP 1069.002 A1) as
/// docs/reference.md gives it: the declaration apps type-check against says
/// options in and the record out. Kept beside the tsc check (the async lane),
/// which the default checks skip: an Ibex refresh once replaced the
/// declaration with the engine's positional binding and nothing failed.
#[test]
fn generated_request_init_names_cache_modes_and_preloads() {
    let declarations = contract::typescript(&contract::compile(CONTRACT).unwrap()).unwrap();
    assert!(declarations.contains("exactUploadProgress?: false;"));
    assert!(declarations.contains(r#"Omit<RequestInit, "exactUploadProgress"> & { exactUploadProgress?: boolean; exactStream:"#));
    assert!(declarations
        .contains("exactBodyFrom?: string | { path: string; start?: number; end?: number };"));
    assert!(declarations.contains("exactPreload?: string;"));
    assert!(declarations.contains("exactPrefetch?: boolean;"));
    assert!(declarations.contains(
        "Checked on every host; the request is made as written. No host holds its reply yet."
    ));
    assert!(declarations.contains("cache?: \"default\" | \"no-store\" | \"reload\" | \"no-cache\" | \"force-cache\" | \"only-if-cached\";"));
}

#[test]
fn compress_image_is_declared_as_the_docs_give_it() {
    let declared = include_str!("../../../../data/storage.d.ts");
    for line in [
        "compressImage(from: string, to: string, options: CompressImageOptions): Promise<CompressedImage>;",
        "readonly maxDimension: number;",
        "readonly maxBytes: number;",
        "readonly type?: \"image/jpeg\" | \"image/png\";",
        "readonly type: \"image/jpeg\" | \"image/png\";",
        "readonly width: number;",
        "readonly height: number;",
        "readonly size: number;",
        "readonly path: string;",
        "transformImage(from: string, to: string, options?: TransformImageOptions): Promise<TransformedImage>;",
        "readonly resizeQuality?: \"pixelated\" | \"low\" | \"medium\" | \"high\";",
        "readonly colorSpace: \"srgb\" | \"display-p3\" | \"other\";",
        "readonly metadata: \"keep\" | \"no-location\" | \"none\";",
    ] {
        assert!(declared.contains(line), "storage.d.ts lost `{line}`");
    }
    // The engine's positional binding is the prelude's to adapt, never the app's.
    assert!(!declared.contains("compressImage(from: string, to: string, maxDimension"));
    let reference = include_str!("../../../reference/docs/reference.md");
    assert!(
        reference.contains("`storage.fs.compressImage(from, to, {maxDimension, maxBytes, type})`")
    );
    assert!(reference.contains("`storage.fs.transformImage(from, to, options)`"));
}

#[test]
fn the_cli_emits_types_and_refuses_bad_inputs_without_touching_last_good_output() {
    let fixture = Folder::new();
    fixture.write("app.contract", CONTRACT);
    let invoke = cli(&fixture);
    let stdout = invoke(&["types", "app.contract"]);
    assert!(stdout.status.success());
    let written = invoke(&["types", "app.contract", "-o", "app.d.ts"]);
    assert!(written.status.success());
    assert!(written.stdout.is_empty());
    assert_eq!(
        String::from_utf8_lossy(&written.stderr),
        "types: wrote app.d.ts\n"
    );
    assert_eq!(
        stdout.stdout,
        std::fs::read(fixture.join("app.d.ts")).unwrap()
    );
    for args in [
        vec!["types"],
        vec!["types", "app.contract", "-o"],
        vec!["types", "app.contract", "--unknown"],
    ] {
        assert_eq!(invoke(&args).status.code(), Some(2));
    }
    fixture.write(
        "app.json",
        r#"{"app":{"id":"dev.exact.items","name":"Items"},"dataActor":{"scope":"session-reset","sources":["search"]}}"#,
    );
    fixture.write(
        "app.ts",
        "export function search(query: string) { return [] }",
    );
    let actor = invoke(&["types", "app.contract"]);
    assert!(actor.status.success());
    let text = String::from_utf8(actor.stdout).unwrap();
    let declaration = text
        .lines()
        .find(|line| line.contains("interface __ActorReads"))
        .expect("missing actor declaration");
    assert!(declaration.contains(r#""search""#));
    assert!(!declaration.contains(r#""find""#));
    fixture.write("app.contract", "not a contract");
    assert_eq!(
        invoke(&["types", "app.contract", "-o", "app.d.ts"])
            .status
            .code(),
        Some(1)
    );
    assert_eq!(
        stdout.stdout,
        std::fs::read(fixture.join("app.d.ts")).unwrap()
    );
}

#[test]
fn malformed_plan_tables_are_refused_before_generating_types() {
    let mut plan = contract::compile(CONTRACT).unwrap();
    plan.sources[0].params.len = u32::MAX;
    assert!(contract::typescript(&plan).is_err());
}

#[test]
fn router_shapes_are_already_named_by_the_plan_type_generator() {
    let plan = contract::compile(include_str!("../../../corpus/routes.contract")).unwrap();
    let declaration = contract::typescript(&plan).unwrap();
    for name in ["Router", "Tab", "Entry", "Params"] {
        let (id, row) = plan
            .types
            .iter()
            .enumerate()
            .find(|(_, r)| plan.str(r.name) == name)
            .unwrap();
        let prefix = format!("type T{id} = {{ ");
        let line = declaration
            .lines()
            .find(|l| l.starts_with(&prefix))
            .unwrap();
        for field in
            &plan.fields[row.fields.start as usize..(row.fields.start + row.fields.len) as usize]
        {
            assert!(line.contains(&format!("\"{}\": T{};", plan.str(field.name), field.ty.0)));
        }
    }
}

// LLP 1116.006 D7: a builder reads the top of app.contract.d.ts, not its declarations.
#[test]
fn the_file_opens_with_what_app_ts_writes_one_line_each() {
    let declaration = contract::typescript(&contract::compile(CONTRACT).unwrap()).unwrap();
    let top: Vec<&str> = declaration.lines().take(30).collect();
    for line in [
        "//   export find: (string) => Item | null",
        "//   export save: (string, boolean) => Item",
        "//   export search: (string) => Item[]",
        "// Named record shapes are exported directly below (and via `type Item = Result<'save'>`).",
        "//   Item = { id: string; enabled: boolean; scores: number[]; child: string | null }",
    ] {
        assert!(
            top.contains(&line),
            "{line} is not in the top:\n{}",
            top.join("\n")
        );
    }
    // Comments only, ahead of the declarations, which are as they were.
    let summary = declaration.split("\n\n").next().unwrap();
    assert!(summary.lines().all(|l| l.starts_with("//")), "{summary}");
    assert!(declaration.contains("\nexport interface SourceMap {\n  \"find\": { args: [T"));

    // The router's shapes are the runner's, so they are left out; a shape names the shapes inside it.
    let routes = contract::typescript(
        &contract::compile(include_str!("../../../corpus/routes.contract")).unwrap(),
    )
    .unwrap();
    let summary = routes.split("\n\n").next().unwrap();
    for name in ["Router", "Tab", "Entry", "Params"] {
        assert!(!summary.contains(&format!("//   {name} = ")), "{summary}");
    }
    assert!(
        summary
            .lines()
            .any(|l| l == "//   export loadPeople: (string[]) => Person[]"),
        "{summary}"
    );
    assert!(
        summary
            .lines()
            .any(|l| l == "//   Person = { id: string; name: string; post: string }"),
        "{summary}"
    );
    assert!(
        summary.contains("`type Person = Result<'loadPeople'>[number]`"),
        "{summary}"
    );
}

#[test]
fn the_summary_preserves_enum_members_and_array_precedence() {
    for (field_type, summary_type) in [
        (r#"enum<"open", "done">"#, r#""open" | "done""#),
        (r#"enum<"open", "done">[]"#, r#"("open" | "done")[]"#),
        (
            r#"option<enum<"open", "done">>"#,
            r#""open" | "done" | null"#,
        ),
        (
            r#"option<enum<"open", "done">[]>"#,
            r#"("open" | "done")[] | null"#,
        ),
        (
            r#"option<enum<"open", "done">>[]"#,
            r#"("open" | "done" | null)[]"#,
        ),
        (r#"enum<"open", "done">[][]"#, r#"("open" | "done")[][]"#),
        (r#"enum<"open">[]"#, r#""open"[]"#),
        (
            r#"enum<"say \"hi\"", "back\\slash">"#,
            r#""say \"hi\"" | "back\\slash""#,
        ),
        ("enum<\"a\u{2028}b\">", r#""a\u2028b""#),
        ("enum<\"a\u{2029}b\">", r#""a\u2029b""#),
    ] {
        let source = format!(
            "type Item = {{\n  id: string,\n  kind: {field_type},\n}}\n\n\
             component App\n  resource item = load() as shape Item\n  view\n    text \"hi\"\n"
        );
        let declaration = contract::typescript(&contract::compile(&source).unwrap()).unwrap();
        let summary = declaration.split("\n\n").next().unwrap();
        let expected = format!("//   Item = {{ id: string; kind: {summary_type} }}");
        assert!(
            summary.lines().any(|line| line == expected),
            "{expected} is missing for {field_type}:\n{summary}"
        );
    }
}

#[test]
fn a_contract_without_sources_has_no_summary() {
    let declaration = contract::typescript(
        &contract::compile("component App\n  view\n    text \"hi\"\n").unwrap(),
    )
    .unwrap();
    assert!(!declaration.contains("What app.ts writes"));
    assert!(declaration.starts_with(
        "// @generated from Contract source signatures; do not edit.\n\
         // Static types do not replace runtime shape, identity, or grant checks.\n\n"
    ));
}

#[test]
fn unknown_handlers_continue_through_siblings_children_and_timer_targets() {
    let source="component App\n  action save\n    let done = true\n  task first mount\n    every(1000, saev)\n  task second mount\n    every(2000, svae)\n  view\n    column\n      button \"Save\" press=saev\n      column\n        button \"Save again\" press=svae\n";
    let timers = source
        .replace("press=saev", "press=save")
        .replace("press=svae", "press=save");
    let errors = contract::compile_path_source_all(Path::new("app.contract"), &timers, false)
        .err()
        .expect("unknown actions refuse");
    let unknown: Vec<_> = errors
        .iter()
        .filter(|e| e.id == "analyze-unknown-action")
        .collect();
    assert_eq!(unknown.len(), 2, "{errors:?}");
    assert!(
        unknown.iter().all(
            |e| e.message.contains("save") || e.related.iter().any(|r| r.note.contains("save"))
        ),
        "{unknown:?}"
    );
}

#[test]
fn declarations_cover_every_platform_arm_across_targeted_builds() {
    let app = r#"type Host = { platform: string }
type Item = { name: string }
style Tiles:
  display="grid"
  grid-template-columns="repeat(auto-fill, minmax(calc(120px + 10%), 1fr))"

component App:
  resource host = exactPage() as shape Host
  view:
    column:
      if host.platform == "web":
        WebTiles()
      if host.platform == "ios":
        Panel()
      text "All"

component WebTiles:
  resource item = load() as shape Item
  state quote = ""
  action pick(s: Selection):
    quote = s.text
  view:
    view class=Tiles:
      column data-markdown-source=item.name selectionchange=pick:
        text item.name
      iframe "/guest" title="Guest"

component Panel:
  mutation outcome as shape Item
  action save:
    send outcome = save("item")
  view:
    view backgroundMaterial="glass":
      button "Save" press=save
"#;
    let fixture = Folder::new();
    fixture.write(
        "app.json",
        r#"{"app":{"id":"org.example.tiles","name":"Tiles"},"data":["markdown-source"]}"#,
    );
    fixture.write("app.contract", app);
    let run = cli(&fixture);
    let types = || run(&["types", "app.contract", "-o", "app.contract.d.ts"]);
    let generated = types();
    assert!(generated.status.success(), "{generated:?}");
    let read = || std::fs::read_to_string(fixture.join("app.contract.d.ts")).unwrap();
    let all = read();
    assert!(all.contains("export type Item = "));
    assert!(all.contains(r#"export type ResourceSource = "load";"#));
    assert!(all.contains(r#"export type MutationSource = "save";"#));

    let build = |host| run(&["build", "app.contract", "--dev", "--target", host]);
    for host in ["web", "ios", "macos", "android"] {
        fixture.write("app.contract.d.ts", "stale");
        let built = build(host);
        assert!(built.status.success(), "{host}: {built:?}");
        assert!(read() == all, "{host} changed the app's declarations");
    }

    fixture.write("app.contract", &app.replace(r#"== "web""#, r#"== "ios""#));
    let refused = build("ios");
    assert_eq!(refused.status.code(), Some(1), "{refused:?}");
    let error = String::from_utf8(refused.stderr).unwrap();
    assert!(
        error.contains("Native grid tracks") && error.contains("selectionchange"),
        "{error}"
    );
    assert!(read() == all);

    fixture.write("app.contract", &app.replace("item.name", "item.price"));
    let bad = types();
    assert_eq!(bad.status.code(), Some(1), "{bad:?}");
    assert!(String::from_utf8_lossy(&bad.stderr).contains("[type-unknown-field]"));
    assert!(read() == all);
}

#[test]
fn types_check_is_read_only_and_build_reports_only_changed_declarations() {
    let fixture = Folder::new();
    fixture.write("app.contract", CONTRACT);
    let run = cli(&fixture);
    let check = || run(&["types", "--check", "app.contract"]);
    assert_eq!(check().status.code(), Some(1));
    assert!(!fixture.join("app.contract.d.ts").exists());
    fixture.write("app.contract.d.ts", "stale");
    assert_eq!(check().status.code(), Some(1));
    assert_eq!(
        std::fs::read_to_string(fixture.join("app.contract.d.ts")).unwrap(),
        "stale"
    );
    // Under --json the array is the whole reply: the declaration is rewritten unsaid.
    let built = run(&["build", "app.contract", "--json"]);
    assert!(built.status.success(), "{built:?}");
    assert_eq!(built.stdout, b"[]\n");
    assert!(built.stderr.is_empty(), "{built:?}");
    assert!(check().status.success());
    fixture.write("app.contract.d.ts", "stale");
    let built = run(&["build", "app.contract"]);
    assert!(String::from_utf8_lossy(&built.stderr)
        .contains("app.contract.d.ts: regenerated, since a source's signature changed"));
    assert!(check().status.success());
    let repeated = run(&["build", "app.contract", "--json"]);
    assert!(repeated.status.success());
    assert!(repeated.stderr.is_empty());
    assert!(run(&["types", "app.contract", "-o", "other.d.ts"])
        .status
        .success());
    assert!(
        run(&["types", "app.contract", "--check", "-o", "other.d.ts"])
            .status
            .success()
    );
}

#[test]
fn refreshes_does_not_declare_a_typescript_overlay_hook() {
    let dts = contract::typescript(&contract::compile(CONTRACT).unwrap()).unwrap();
    assert!(dts.contains("export type MutationSource = \"save\";"));
    assert!(!dts.contains("export type Overlay ="));
    assert!(!dts.contains("export type Write ="));
}

#[test]
fn mutation_source_types_follow_compiled_sends_in_imported_and_inlined_actions() {
    let fixture = Folder::new();
    fixture.write(
        "composer.contract",
        "component Composer\n  props\n    post: action\n  state taps = 0\n  action activate\n    taps = taps + 1\n    post()\n  view\n    button \"Post\" press=activate\n",
    );
    fixture.write(
        "app.contract",
        "use Composer from \"./composer.contract\"\ncomponent App\n  resource status = status() as shape bool\n  mutation posted as shape bool\n  mutation changed as shape bool\n  action post\n    send posted = post-note()\n  action change\n    send changed = change-note()\n  view\n    column\n      Composer(post=post)\n      Composer(post=post)\n      button \"Change\" press=change\n",
    );
    let plan = contract::compile_path(&fixture.join("app.contract")).unwrap();
    let declarations = contract::typescript(&plan).unwrap();
    assert!(
        declarations.contains("export type MutationSource = \"change-note\" | \"post-note\";"),
        "{declarations}"
    );
    let plan = contract::compile(
        "component App\n  resource ready = status() as shape bool\n  view\n    text \"Ready\"\n",
    )
    .unwrap();
    assert!(contract::typescript(&plan)
        .unwrap()
        .contains("export type MutationSource = never;"));
}

#[test]
fn named_record_types_exported_without_builtin_or_container_collisions() {
    let src = r#"type A0 = {
  count: number = 3,
}
type Write = {
  id: number,
  status: A0,
}
type Overlay = {
  writes: Write[],
}
type TextStats = {
  words: number,
  chars: number,
}
type Result = {
  code: string,
}
type Store = {
  name: string,
}
component App:
  resource stats = analyze("hi") as shape TextStats else empty(words=0, chars=0)
  resource res = check() as shape Result else empty(code="")
  resource st = loadStore() as shape Store else empty(name="")
  resource layer = loadLayer() as shape Overlay
  view:
    column:
      text stats.words
      text st.name
      text res.code
"#;
    let plan = contract::compile(src).unwrap();
    let dts = contract::typescript(&plan).unwrap();
    for name in ["TextStats", "Overlay", "Write", "A0"] {
        assert!(
            dts.contains(&format!("export type {name} = T")),
            "authored record {name} must be exported"
        );
    }
    assert_eq!(dts.matches("type A0 = ").count(), 1);
    assert!(dts.contains(r#"{ "count"?: __A"#));
    assert!(dts.contains(r#"{ "count": T"#));
    assert!(dts.contains("result: __A") && dts.contains("settled: T"));
    assert!(
        !dts.contains("export type Result = T"),
        "built-in collision Result must NOT be re-exported"
    );
    assert!(
        !dts.contains("export type Store = T"),
        "built-in collision Store must NOT be re-exported"
    );
    for forbidden in [
        "export type list =",
        "export type option =",
        "export type enum =",
        "export type string =",
        "export type number =",
        "export type bool =",
    ] {
        assert!(!dts.contains(forbidden), "must not export `{forbidden}`");
    }
}

#[test]
fn field_defaults_type_nullable_tool_inputs() {
    let mut b = exact_plan::builder::PlanBuilder::new(0, 0);
    let flag = b.primitive(exact_plan::TypeKind::Bool);
    let source = b.source("prompt", &[], flag);
    let tool = serde_json::json!({"toolInputs":[{"name":"save","inputSchema":{
        "type":"object","properties":{"seen":{"type":["boolean","null"]}},"required":[]
    }}]});
    b.module(
        source,
        ("prompt", "@exact/language-model"),
        "prompt",
        true,
        false,
        "always",
        "",
        &tool.to_string(),
    );
    let declared = contract::typescript(&b.finish().unwrap()).unwrap();
    // The rest of the schema holds the members of an enum, the items of a list and the fields
    // of a record.
    assert!(declared.contains(
        "readonly [infer T, 'null'] } ? SchemaInput<Omit<S, 'type'> & { type: T }, D> | null"
    ));
}

#[test]
fn prerender_checks_the_actor_sources_of_each_route() {
    let app = Folder::new();
    app.write("app.json", r#"{"app":{"id":"dev.exact.feed","name":"Feed"},"modules":["app-sources"],"dataActor":{"scope":"session-reset","sources":["loadFeed"]}}"#);
    let feed = "export async function loadFeed() { return 'ok' }";
    app.write("app.ts", feed);
    let source = r#"routes nav:
  tab home "/" render=build Landing
  tab feed "/feed" render=client Feed

component App():
  view:
    main:
      outlet

component Landing():
  view:
    text "Landing"

component Feed():
  view:
    Items()

component Items():
  resource items = loadFeed() as shape string
  view:
    text items
"#;
    let compile = |text: &str| {
        app.write("app.contract", text);
        contract::compile_path(&app.join("app.contract"))
    };
    compile(source).unwrap();
    let local = source.replace(
        "  view:\n    main:",
        "  derive target = localId(\"root\")\n  view:\n    main id=target:",
    );
    compile(&local).unwrap();
    let refuse = |text: String, route: &str| {
        let error = compile(&text)
            .err()
            .expect("actor reached during prerender");
        assert_eq!(error.id, "app-manifest", "{error:?}");
        for word in [route, "loadFeed", "render=client"] {
            assert!(error.message.contains(word), "{error:?}");
        }
    };
    for (route, page) in [
        ("home", "  home \"/home\""),
        ("about", "about \"/about\""),
        ("notfound", "notfound"),
    ] {
        refuse(
            source.replace(
                "  tab home \"/\" render=build Landing\n  tab feed \"/feed\" render=client Feed",
                &format!("  tab feed \"/\" render=client Feed\n  {page} render=build Landing"),
            ),
            route,
        );
    }
    refuse(local.replace("render=client", "render=build"), "feed");
    refuse(source.replace("render=client", "render=build"), "feed");
    refuse(source.replace("text \"Landing\"", "Items()"), "home");
    app.write(
        "app.ts",
        &format!("{feed}\nexport async function indirect() {{ return loadFeed() }}"),
    );
    refuse(
        source
            .replace(
                "component Landing():",
                "component Landing():\n  resource label = indirect() as shape string",
            )
            .replace("text \"Landing\"", "text label"),
        "home",
    );
    let provided = source
        .replace(
            "component App():",
            "component App():\n  resource label = indirect() as shape string else loadFeed()\n  provide:\n    title = label",
        )
        .replace("component Landing():", "component Landing():\n  inject:\n    title: string")
        .replace("text \"Landing\"", "text title");
    refuse(provided, "Route `home` reaches session source `loadFeed`");
    app.write("app.ts", feed);
    let shell = source.replace("routes nav:", "routes nav shell=Frame:");
    refuse(format!("{shell}\ncomponent Frame():\n  slot\n  view:\n    column:\n      Items()\n      children\n"), "home");
    app.write("app.rs", "exact_app::export!(App: publicTitle);");
    refuse(
        source
            .replace(
                "component Landing():",
                "component Landing():\n  resource title = publicTitle() as shape string",
            )
            .replace("text \"Landing\"", "text title"),
        "Route `home` reaches `publicTitle` in app.rs",
    );
}
