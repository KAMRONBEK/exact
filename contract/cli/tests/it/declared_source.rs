//! LLP 1162.001: a `source` declared in `app.contract` is checked, written to
//! the plan's `fetches` table, and left out of the data module's types.

use crate::folder::Folder;

const APP: &str = r#"type Current = {
  temperature_2m: number,
}

type Ack = {
  id: string,
}

source weather(latitude: number, place: string) -> Current:
  url "https://API.example.test:443/v1?lat={latitude}&q={place}"
  header "X-Key" "k-{place}"
  pointer "/current"

source save(title: string) -> Ack:
  url "https://api.example.test/items"
  method "POST"
  body json

component App:
  resource now = weather(1, "a") as shape Current
  resource other = loadOther() as shape Current
  mutation saved as shape Ack
  action add:
    send saved = save("Milk")
  view:
    text `${now.temperature_2m} ${other.temperature_2m}`
"#;

#[test]
fn stateless_fetch_grant_only_warns_outside_the_declared_origins() {
    let app = super::diagnostics::App::new();
    let path = app.write("app.contract", APP);
    for (target, count) in [
        ("https://api.example.test", 0),
        ("https://*.example.test", 0),
        ("https:", 0),
        ("https://api.example.test:444", 1),
    ] {
        app.write(
            "app.ts",
            &format!("export const grants = `clock\n  net.fetch {target}`;\nexport function loadOther() {{ return {{temperature_2m: 0}}; }}"),
        );
        let report = contract::check_path(&path);
        assert!(report.ok, "{:?}", report.diagnostics);
        assert_eq!(report.diagnostics.len(), count, "{target}");
        let (compiled, warnings) =
            contract::compile_path_for_build(&path, Default::default(), Some("ios"))
                .unwrap()
                .compiled;
        compiled.unwrap();
        assert_eq!(warnings.len(), count, "{target}");
    }
}

#[test]
fn a_declaration_is_written_to_the_plan_with_its_origin() {
    let plan = contract::compile(APP).unwrap();
    let row = plan.fetch_named("weather").expect("the declared row");
    assert_eq!(plan.str(row.method), "GET");
    assert_eq!(plan.str(row.origin), "https://api.example.test");
    assert_eq!(plan.str(row.pointer), "/current");
    let params: Vec<_> = plan.fetch_parts(row.params).map(|(n, _)| n).collect();
    assert_eq!(params, ["latitude", "place"]);
    let headers: Vec<_> = plan.fetch_parts(row.headers).collect();
    assert_eq!(headers, [("X-Key", "k-{place}")]);
    let save = plan.fetch_named("save").unwrap();
    assert_eq!(
        (plan.str(save.method), plan.str(save.body)),
        ("POST", "json")
    );
    assert!(plan.fetch_named("loadOther").is_none());
    assert_eq!(
        exact_data_seam::grants::declared(&plan),
        ["net.fetch https://api.example.test"]
    );
    // The data module answers `loadOther` alone.
    let types = contract::typescript(&plan).unwrap();
    assert!(types.contains("loadOther"), "{types}");
    assert!(
        !types.contains("weather") && !types.contains("\"save\""),
        "{types}"
    );
}

fn refused(src: &str) -> String {
    match contract::compile(src) {
        Ok(_) => panic!("compiled:\n{src}"),
        Err(e) => format!("{} {}", e.id, e.message),
    }
}

#[test]
fn a_declaration_that_names_no_origin_or_disagrees_with_its_call_is_refused() {
    let head = "type S = {\n  n: number,\n}\n";
    let view = "component App\n  resource r = s(1) as shape S\n  view\n    text `${r.n}`\n";
    for (decl, expected) in [
        ("source s(x: number) -> S:\n  url \"https://{x}/a\"\n", "origin is written out"),
        ("source s(x: number) -> S:\n  url \"/a/{x}\"\n", "absolute"),
        ("source s(x: number) -> S:\n  url \"ftp://a.test/{x}\"\n", "`https` or `http`"),
        ("source s(x: number) -> S:\n  url \"https://a.test/{y}\"\n", "names no parameter"),
        ("source s(x: number) -> S:\n  url \"https://a.test/{secret:t}\"\n", "never the URL"),
        ("source s(x: number) -> S:\n  method \"GET\"\n", "needs a `url`"),
        ("source s(x: number) -> S:\n  url \"https://a.test/\"\n  body json\n", "name its `method`"),
        ("source s(x: number) -> S:\n  url \"https://a.test/\"\n  graphql \"{ a }\"\n  method \"POST\"\n", "takes no `method`"),
        ("source s(x: number) -> S:\n  url \"https://a.test/\"\n  header \"Origin\" \"x\"\n", "browser sets itself"),
        ("source s(x: number) -> S:\n  url \"https://a.test/\"\n  pointer \"data\"\n", "JSON Pointer"),
        ("source s(x: string) -> S:\n  url \"https://a.test/{x}\"\n", "type-source-declared"),
    ] {
        let message = refused(&format!("{head}{decl}{view}"));
        assert!(message.contains(expected), "{decl}→ {message}");
    }
    // A record goes in a body, never a URL.
    let message = refused(&format!(
        "{head}source s(x: S) as shape S\n  url \"https://a.test/{{x}}\"\ncomponent App\n  resource r = s(S(n=1)) as shape S\n  view\n    text `${{r.n}}`\n"
    ));
    assert!(message.contains("body json"), "{message}");
}

/// A call's argument is typed by the declared parameter it fills: a member
/// literal is that enum, and `none` or `[]` that option or list.
#[test]
fn a_call_argument_takes_its_declared_parameter_type() {
    let enums = r#"type R = {
  n: number,
}

source search(kind: enum<"a", "b">) -> R:
  url "https://api.example.test/s?k={kind}"

source save(kind: enum<"a", "b">) -> R:
  url "https://api.example.test/save"
  method "POST"
  body json

component App:
  state q = "a"
  resource r = search("a") as shape R
  mutation m as shape R
  action go:
    send m = save("b")
  view:
    text `${r.n} ${q}`
"#;
    let typed = |param: &str, arg: &str| {
        format!(
            "type R = {{\n  n: number,\n}}\n\nsource search({param}) -> R:\n  url \"https://api.example.test/s\"\n  method \"POST\"\n  body json\n\ncomponent App:\n  resource r = search({arg}) as shape R\n  view:\n    text `${{r.n}}`\n"
        )
    };
    let mut failed = Vec::new();
    for src in [
        enums.to_string(),
        typed("tag: string?", "none"),
        typed("ids: string[]", "[]"),
        typed("ids: string[]?", "some([])"),
    ] {
        if let Err(e) = contract::compile(&src) {
            failed.push(format!("{} {}", e.id, e.message));
        }
    }
    assert!(failed.is_empty(), "{failed:#?}");
    // A literal that is no member, or a string that may be none, is refused.
    for (from, to) in [
        ("search(\"a\")", "search(\"z\")"),
        ("search(\"a\")", "search(q)"),
        ("save(\"b\")", "save(q)"),
    ] {
        let message = refused(&enums.replace(from, to));
        assert!(message.contains("type-source-declared"), "{to}: {message}");
    }
}

/// A state a later action fills can leave the argument's branches disagreeing.
#[test]
fn an_argument_whose_branches_disagree_after_a_write_is_refused() {
    let src = r#"type R = {
  n: number,
}

source search(kind: enum<"a", "b">) as shape R
  url "https://api.example.test/s?k={kind}"

component App
  state pick = none
  resource r = search(match pick { case some(v) => v, case none => "a" }) as shape R
  action set(v)
    pick = some(v)
  view
    column
      button press=set(1)
        text "Set"
      text `${r.n}`
"#;
    let message = refused(src);
    assert!(message.starts_with("type-branches"), "{message}");
}

/// A route's `pages=` call and a placeholder's call are typed the same way.
#[test]
fn pages_and_placeholder_calls_take_their_declared_parameter_types() {
    let pages = |arg: &str| {
        format!(
            "source ids(kind: enum<\"a\", \"b\">) as shape string[]\n  url \"https://api.example.test/ids?k={{kind}}\"\n\nroutes nav\n  home \"/\"\n  item \"/item/:id\" render=build pages=ids({arg})\n\ncomponent App\n  view\n    text \"a\"\n"
        )
    };
    let placeholder = |arg: &str| {
        format!(
            "type R = {{\n  n: number,\n}}\n\nsource search(kind: enum<\"a\", \"b\">) as shape R\n  url \"https://api.example.test/s?k={{kind}}\"\n\ncomponent App\n  resource r = search(\"a\") as shape R else search({arg})\n  view\n    text `${{r.n}}`\n"
        )
    };
    for src in [pages("\"a\""), placeholder("\"b\"")] {
        if let Err(e) = contract::compile(&src) {
            panic!("{} {}\n{src}", e.id, e.message);
        }
    }
    for src in [pages("\"z\""), pages("1"), placeholder("\"z\"")] {
        let message = refused(&src);
        assert!(message.contains("type-source-declared"), "{message}");
    }
}

#[test]
fn a_declaration_outside_the_root_file_is_refused() {
    let dir = Folder::new();
    std::fs::write(
        dir.join("app.contract"),
        "use Card from \"./card.contract\"\ncomponent App\n  view\n    Card()\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("card.contract"),
        "type S = {\n  n: number,\n}\nsource s() -> S:\n  url \"https://a.test/\"\ncomponent Card:\n  view:\n    text \"card\"\n",
    )
    .unwrap();
    let error = contract::compile_path(&dir.join("app.contract")).unwrap_err();
    assert_eq!(error.id, "contract-source-root", "{}", error.message);
    std::fs::write(
        dir.join("app.contract"),
        "use Card, s from \"./card.contract\"\ncomponent App\n  resource n = s()\n  view\n    Card()\n",
    )
    .unwrap();
    let error = contract::compile_path(&dir.join("app.contract")).unwrap_err();
    assert_eq!(error.id, "contract-source-root", "{}", error.message);
    assert!(error.message.contains("Move it to `app.contract`"));

    // The remedy: the source in the root, called from a component without `use`.
    let source = "source s() -> S:\n  url \"https://a.test/\"\n";
    std::fs::write(dir.join("types.contract"), "type S = { n: number }\n").unwrap();
    std::fs::write(
        dir.join("app.contract"),
        format!("use Card from \"./card.contract\"\nuse S from \"./types.contract\"\n{source}component App\n  view\n    Card()\n"),
    )
    .unwrap();
    std::fs::write(
        dir.join("card.contract"),
        "component Card:\n  resource got = s()\n  view:\n    text `${got.n}`\n",
    )
    .unwrap();
    contract::compile_path(&dir.join("app.contract")).unwrap_or_else(|e| panic!("{e}"));
}

#[test]
fn a_declaration_formats_unchanged() {
    for line in ["", "  refusal \"error\"\n", "  refusal none\n"] {
        let source = APP.replace("  pointer", &format!("{line}  pointer"));
        assert_eq!(contract_syntax::fmt::format(&source).unwrap(), source);
    }
    let longest = format!("/{}", "a".repeat(127));
    for name in [
        "échec",
        &"é".repeat(64),
        "two words",
        "/error/code",
        "/errors/0/code",
        "/a.b/c~1d/~01",
        &longest,
    ] {
        let app = APP.replace("  pointer", &format!("  refusal \"{name}\"\n  pointer"));
        let plan = contract::compile(&app).unwrap();
        let weather = plan.fetch_named("weather").unwrap();
        assert_eq!(plan.refusal_field(weather.source), Some(name));
    }
}

#[test]
fn live_is_one_word_on_a_source_that_only_reads() {
    let source = APP.replace("  pointer", "  live\n  pointer");
    assert_eq!(contract_syntax::fmt::format(&source).unwrap(), source);
    let plan = contract::compile(&source).unwrap();
    assert!(plan.is_live(plan.fetch_named("weather").unwrap().source));
    let read = "source read() -> string:\n  url \"https://posts.example\"";
    let app = "\ncomponent App:\n  resource item = read()\n  view:\n    text item\n";
    contract::compile(&format!("{read}\n  method \"POST\"\n  live{app}")).unwrap();
    for (declaration, fix) in [
        ("live 1", "alone on its line"),
        ("live \"1s\"", "alone on its line"),
        ("live\n  live", "live"),
        (
            "method \"PATCH\"\n  live",
            "Remove `live` from `source read`",
        ),
        (
            "method \"DELETE\"\n  live",
            "Remove `live` from `source read`",
        ),
        (
            "graphql \"mutation { add }\"\n  live",
            "Remove `live` from `source read`",
        ),
    ] {
        let why = refused(&format!("{read}\n  {declaration}{app}"));
        assert!(why.contains(fix), "{declaration}: {why}");
    }
    let api = "api demo:\n  url \"https://posts.example\"\n  live\n  source read() -> string";
    let why = refused(&format!("{api}{app}"));
    assert!(why.contains("Move `live` from the `api`"), "{why}");
}

/// Everything else a source can be used for asks once, so it needs a source of its own.
#[test]
fn live_is_refused_where_an_answer_is_asked_for_once() {
    let app = |id: &str, declarations: &str| {
        format!(
            r#"type Item = {{ id: string, text: string }}
source read({id}) -> Item:
  url "https://posts.example/item"
  live
component App:
  state ids = ["a"]
{declarations}
  view:
    text "ok"
"#
        )
    };
    for (id, declarations, fix) in [
        (
            "id: string",
            "  resource items = read(id) for id in ids key=id as shape Item",
            "Remove `live` from `read`, or `for` from `items`",
        ),
        (
            "",
            "  mutation saved as shape Item\n  action save():\n    send saved = read()",
            "a second source without `live`",
        ),
    ] {
        let source = app(id, declarations);
        contract::compile(&source.replace("  live\n", "")).unwrap();
        let why = refused(&source);
        assert!(why.contains(fix), "{why}");
    }
    let endpoint = app(
        "id: string",
        "  resource items = posts.read(id) for id in ids key=id as shape Item",
    )
    .replacen(
        "source read",
        "api posts:\n  url \"https://posts.example\"\n  source read",
        1,
    )
    .replacen(
        "  url \"https://posts.example/item\"\n  live",
        "    get \"/item\"\n    live",
        1,
    );
    let why = refused(&endpoint);
    assert!(why.contains("Remove `live` from"), "{why}");
}

#[test]
fn an_event_stream_is_not_also_live() {
    let app = Folder::new();
    let entry = app.join("app.contract");
    let source = r#"source changes() -> string:
  url "https://requests.example/changes"
  live
component App:
  state latest = ""
  resource event = changes()
  action record():
    latest = event
  view:
    text latest
"#;
    let manifest = r#"{"name":"Stream","app":{"id":"dev.exact.stream","name":"Stream"},"event_streams":{"event":{"on_event":"record"}}}"#;
    std::fs::write(app.join("app.json"), manifest).unwrap();
    std::fs::write(&entry, source).unwrap();
    let compile = || contract::compile_path_mapped_with_omissions(&entry, false).map(|_| ());
    let errors = format!("{:?}", compile().unwrap_err());
    assert!(errors.contains("Remove `live` from `changes`"), "{errors}");
    std::fs::write(&entry, source.replace("  live\n", "")).unwrap();
    compile().unwrap();
}

#[test]
fn only_a_declared_stream_reads_its_answer_as_an_option() {
    let app = Folder::new();
    let entry = app.join("app.contract");
    let source = r#"source room(id: string) -> string:
  url "https://requests.example/{id}"
component App:
  state id = "a"
  resource event = room(id) as shape string?
  action record():
    id = "b"
  view:
    text (match event { case some(e) => e, case none => "none" })
"#;
    std::fs::write(&entry, source).unwrap();
    let compile = |streams: &str| {
        let manifest = format!(
            r#"{{"name":"Rooms","app":{{"id":"dev.exact.rooms","name":"Rooms"}}{streams}}}"#
        );
        std::fs::write(app.join("app.json"), manifest).unwrap();
        contract::compile_path_mapped_with_omissions(&entry, false).map(|_| ())
    };
    let errors = format!("{:?}", compile("").unwrap_err());
    assert!(errors.contains("type-source-declared"), "{errors}");
    let streams = r#","event_streams":{"event":{"on_event":"record"}}"#;
    compile(streams).unwrap();
    // An ordinary resource and a placeholder read one answer in the shape of the source.
    let listed = "source list(id: string) -> string?:\n  url \"https://requests.example/list/{id}\"\ncomponent App:";
    let source = source.replace("component App:", listed);
    for ordinary in [
        "resource once = room(\"a\") as shape string?",
        "resource other = list(id) as shape string? else room(\"a\")",
    ] {
        let with = source.replace("  view:\n", &format!("  {ordinary}\n  view:\n"));
        std::fs::write(&entry, with).unwrap();
        let errors = format!("{:?}", compile(streams).unwrap_err());
        assert!(errors.contains("type-source-declared"), "{errors}");
    }
}

#[test]
fn refusal_must_name_one_http_member_at_its_declaration() {
    let source = "source read() -> string:\n  url \"https://posts.example\"";
    let api = "api demo:\n  url \"https://posts.example\"";
    let app = "\ncomponent App:\n  view:\n    text \"ok\"\n";
    for declaration in [
        "refusal \"\"",
        "refusal \"reason\"",
        "refusal \"/reason\"",
        "refusal \"/error/~2\"",
        "refusal \"/error~\"",
        "refusal \"/a\u{7f}\"",
        &format!("refusal \"/{}\"", "a".repeat(128)),
        "refusal \"data.error\"",
        "refusal \"a/b\"",
        "refusal \"   \"",
        "refusal \"constructor\"",
        "refusal \"prototype\"",
        "refusal \"__proto__\"",
        "refusal \"a\u{7f}\"",
        &format!("refusal \"{}\"", "a".repeat(129)),
        &format!("refusal \"{}a\"", "é".repeat(64)),
        "refusal 1",
        "refusal error",
        "refusal \"error\" \"code\"",
        "refusal \"error\"\n  refusal \"detail\"",
    ] {
        for (prefix, suffix) in [
            (source, ""),
            (api, "\n  source read() -> string:\n    refusal none"),
        ] {
            let input = format!("{prefix}\n  {declaration}{suffix}{app}");
            let Err(e) = contract::compile(&input) else {
                panic!("{input}")
            };
            assert!(e.message.contains("refusal"), "{e:?}");
            assert_eq!(e.span.line, declaration.lines().count() as u32 + 2, "{e:?}");
        }
    }
    let remote = source.replace("-> string", "as remote X3RS");
    assert!(refused(&format!("{api}\n  refusal none{app}")).contains("refusal"));
    assert!(refused(&format!("{remote}\n  refusal \"error\"{app}")).contains("refusal"));
}

/// LLP 1162.002: an `api` sets a limit for its sources, and each can replace or clear it.
#[test]
fn a_timeout_is_whole_milliseconds_that_a_source_can_override() {
    let source = APP.replace("  pointer", "  timeout 20000\n  pointer");
    assert_eq!(contract_syntax::fmt::format(&source).unwrap(), source);
    let limit = |source: &str, name: &str| {
        let plan = contract::compile(source).unwrap();
        plan.request_timeout(plan.fetch_named(name).unwrap().source)
    };
    assert_eq!(limit(APP, "weather"), None, "no source has a limit unasked");
    assert_eq!(limit(&source, "weather"), Some(20_000));
    let api = |line: &str| {
        format!(
            "api demo:\n  url \"https://posts.example\"\n  timeout 20000\n  source read() -> string:\n    get \"/item\"{line}\ncomponent App:\n  resource item = demo.read()\n  view:\n    text item\n"
        )
    };
    assert_eq!(limit(&api(""), "demo__read"), Some(20_000));
    assert_eq!(limit(&api("\n    timeout 100"), "demo__read"), Some(100));
    assert_eq!(limit(&api("\n    timeout none"), "demo__read"), None);
    // A browser fires a longer timer at once (HTML, "timers").
    let longest = "\n    timeout 99999999999";
    assert_eq!(limit(&api(longest), "demo__read"), Some(i32::MAX as u32));
    for line in ["99", "0", "1.5", "\"20s\"", "20 s", "soon", ""] {
        let why = refused(&api(&format!("\n    timeout {line}")));
        assert!(
            why.contains("whole number of milliseconds"),
            "{line}: {why}"
        );
    }
    let why = refused(&api("").replacen("timeout 20000", "timeout none", 1));
    assert!(
        why.contains("Remove `timeout none` from the `api`"),
        "{why}"
    );
    let twice = "timeout 20000\n  timeout 100";
    let why = refused(&api("").replacen("timeout 20000", twice, 1));
    assert!(why.contains("Keep only one `timeout` default"), "{why}");
}

/// A stream has no last byte, so it takes no limit, not even its `api`'s.
#[test]
fn an_event_stream_refuses_a_timeout() {
    let app = Folder::new();
    let entry = app.join("app.contract");
    let source = r#"api posts:
  url "https://requests.example"
  timeout 20000
  source changes() -> string:
    get "/changes"
component App:
  state latest = ""
  resource event = posts.changes()
  action record():
    latest = event
  view:
    text latest
"#;
    let manifest = r#"{"name":"Stream","app":{"id":"dev.exact.stream","name":"Stream"},"event_streams":{"event":{"on_event":"record"}}}"#;
    std::fs::write(app.join("app.json"), manifest).unwrap();
    std::fs::write(&entry, source).unwrap();
    let compile = || contract::compile_path_mapped_with_omissions(&entry, false).map(|_| ());
    let errors = format!("{:?}", compile().unwrap_err());
    assert!(errors.contains("`timeout none`"), "{errors}");
    assert!(errors.contains("idle_ms"), "{errors}");
    let cleared = source.replace("\"/changes\"\n", "\"/changes\"\n    timeout none\n");
    std::fs::write(&entry, cleared).unwrap();
    compile().unwrap();
}

const PICTURE: &str = r#"source thumb(id: string, token: string) -> Image
  url "https://photos.example.test/{id}"
  header "Authorization" "Bearer {token}"

component App
  resource picture = thumb("a", "t")
  view
    image picture.src alt="Photo" width=60 height=60
"#;

/// LLP 1162.003.
#[test]
fn a_source_that_answers_an_image_reads_a_picture() {
    let plan = contract::compile(PICTURE).unwrap();
    let row = plan.fetch_named("thumb").unwrap();
    assert!(plan.answers_picture(row));
    let headers: Vec<_> = plan.fetch_parts(row.headers).collect();
    assert_eq!(
        headers,
        [("Authorization", "Bearer {token}"), ("Accept", "image/*")]
    );
    // An app's own type of that name is JSON.
    let own = format!("type Image = {{ src: string }}\n{PICTURE}");
    assert!(!contract::compile(&own).unwrap().has_pictures());

    let resource = "resource picture = thumb(\"a\", \"t\")";
    for (from, to, expected) in [
        ("-> Image", "-> Image[]", "one picture"),
        ("-> Image", "-> Image?", "one picture"),
        ("-> Image", "-> Image\n  pointer \"/a\"", "Remove `pointer`"),
        ("-> Image", "-> Image\n  live", "Remove `live`"),
        (
            resource,
            "resource picture = thumb(\"a\", \"t\") keep",
            "Remove `keep`",
        ),
        (
            resource,
            "resource picture = thumb(\"a\", \"t\")\n  mutation sent as shape Image\n  action go\n    send sent = thumb(\"a\", \"t\")",
            "only a resource can hold",
        ),
    ] {
        let app = PICTURE.replace(from, to);
        let app = app.replace("image picture.src alt=\"Photo\" width=60 height=60", "text \"\"");
        let why = refused(&app);
        assert!(why.contains(expected), "{to}: {why}");
    }
}

#[test]
fn a_host_that_cannot_show_the_picture_of_a_source_refuses_it() {
    let path = std::path::Path::new("app.contract");
    let (plan, map) = contract::compile_path_source_mapped(path, PICTURE).unwrap();
    for host in ["web", "ios", "macos", "android", "linux", "windows"] {
        contract::check_plan_target(&plan, host, Some(&map), path).unwrap();
    }
    for map in [Some(&map), None] {
        let errors = contract::check_plan_target(&plan, "terminal", map, path).unwrap_err();
        let refusal = format!("{errors:?}");
        assert!(refusal.contains("source-image-target"), "{refusal}");
        assert!(refusal.contains("`terminal` cannot show"), "{refusal}");
    }
}

/// A resource with a second source gets the same diagnostics as one without: none more, and none
/// with a name that the author did not write.
#[test]
fn a_second_source_leaves_the_diagnostics_of_the_first_as_they_are() {
    const ROOT: &str = r#"
component App:
  resource x = first("a") as shape string ELSE
  view:
    text x
"#;
    let root = |from: &str, to: &str| ROOT.replace(from, to);
    let second_read = "ELSE\n  resource y = first(1) as shape string ELSE\n";
    let plain_read = "ELSE\n  resource y = first(1) as shape string\n";
    let after_plain = "  resource y = first(1) as shape string\n  resource x";
    let conditions = |expect: &str| {
        root(
            "ELSE",
            &format!(
                r#"ELSE
  requires !failed(x)
  action again(x: string):
    refresh x
  always "settles":
    expect !pending(x)
  after "again" "changes":
    expect {expect}"#
            ),
        )
    };
    let reload = "ELSE\n  action reload(x: string):\n    refresh x\n";
    let sources = |line: &str| {
        format!(
            r#"source first(id: string) -> string:
  url "https://notes.example/{{id}}"{line}
source second() -> string:
  url "https://notes.example/second"
"#
        )
    };
    let row = |read: &str, shown: &str| {
        format!(
            r#"
component App:
  view:
    column:
      for id in ["a"] key=id:
        Row(id=id)
component Row:
  props:
    id: string
  resource x = {read} as shape string ELSE
  view:
    text {shown}
"#
        )
    };
    let screen = r#"
routes nav:
  home "/" Home
component App:
  view:
    main:
      outlet
component Home:
  resource y = first(x) as shape string
  resource x = first("a") as shape string ELSE
  view:
    text `${x}${y}`
"#;
    let gated = |gate: &str| {
        screen
            .replace("  resource y = first(x) as shape string\n", "")
            .replace("ELSE", "ELSE\n  resource y = first(x) as shape string")
            .replace("first(\"a\") as", &format!("first(\"a\") when {gate} as"))
    };
    let files = super::diagnostics::App::new();
    for (line, app, expected) in [
        ("", root("ELSE\n", reload), None),
        ("", root("\"a\"", "1"), Some("type-source-declared")),
        ("", root("\"a\"", ""), Some("type-source-declared")),
        (
            "",
            root("ELSE\n", second_read),
            Some("type-source-signature"),
        ),
        (
            "",
            root("ELSE\n", plain_read),
            Some("type-source-signature"),
        ),
        (
            "",
            root("  resource x", after_plain),
            Some("type-source-signature"),
        ),
        ("", conditions(r#"x != """#), None),
        (
            "",
            conditions(r#"(x.ok ?? "") != """#),
            Some("type-not-a-record"),
        ),
        ("", conditions("x is Ok"), Some("type-outcome-subject")),
        (
            "",
            root(
                "first(\"a\") as shape string ELSE",
                r#"first("a") when enabled as shape string ELSE
  state enabled = true
  action again:
    refresh x
  after "again" "answer":
    expect x is Idle || x is Pending || x is Failed || x is Ok
    expect (x.err?.message ?? "") == ""
    expect (x.ok ?? "") != ""
    expect (match x { case Failed(e) => false, case Pending => false, case Ok(v) => true, case Idle => false })"#,
            ),
            None,
        ),
        (
            "",
            root(
                "ELSE",
                r#"ELSE
  requires x is Ok
  requires (x.ok ?? "") != ""
  always "answer":
    expect x is Ok
    expect (x.ok ?? "") != """#,
            ),
            None,
        ),
        (
            "\n  header \"X-Key\" \"{nope}\"",
            root("", ""),
            Some("source-line"),
        ),
        ("", screen.into(), Some("syntax-child-request-state")),
        ("", gated("x == \"\""), Some("syntax-child-request-state")),
        ("", gated("!pending(x)"), Some("syntax-child-request-state")),
        ("", gated("y == \"\""), Some("syntax-child-request-state")),
        (
            "",
            row("first(id) with \"e\"", "x"),
            Some("syntax-child-request-place"),
        ),
    ] {
        let [without, with] = ["", "else second()"].map(|second| {
            let source = sources(line) + &app.replace("ELSE", second);
            let path = files.write("app.contract", &source);
            let found = contract::check_path(&path).diagnostics.into_iter();
            found
                .map(|e| (e.error.id, e.error.message))
                .collect::<Vec<_>>()
        });
        let ids: Vec<_> = without.iter().map(|(id, _)| id.as_str()).collect();
        assert_eq!(ids, Vec::from_iter(expected));
        assert_eq!(with, without);
    }
}

/// The name is the one of the call, `desk.orders`.
#[test]
fn an_endpoint_that_the_api_does_not_declare_is_named_as_it_is_called() {
    let src = "type Row = { id: string }\napi desk:\n  url \"https://example.test\"\n  source rows() -> Row[40]:\n    get \"/rows\"\ncomponent App:\n  resource list = desk.orders()\n  view:\n    text \"x\"\n";
    let error = contract::compile(src).unwrap_err();
    assert!(error.message.contains("`desk.orders`"), "{error:?}");
    assert!(!error.message.contains("__"), "{error:?}");
}
