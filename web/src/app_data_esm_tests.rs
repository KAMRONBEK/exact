use super::*;

#[test]
fn local_ts_calls_bind_per_root_and_keep_import_aliases() {
    use std::fs;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    fs::write(
        root.join("app.json"),
        r#"{"app":{"id":"example.meter","name":"Meter"},"packages":["local/one","local/two"]}"#,
    )
    .unwrap();
    for slug in ["one", "two"] {
        let dir = root.join("modules").join(slug);
        fs::create_dir_all(dir.join("web")).unwrap();
        fs::write(dir.join("web/index.mjs"), "export async function read(){}").unwrap();
        fs::write(
            dir.join("module.contract"),
            "module:\n  async read(label: string) -> string\n",
        )
        .unwrap();
    }
    let app = root.join("app.ts");
    let source = r#"import {read as first} from 'local/one'
import {other} from './local/one'
export async function lookup():Promise<
    string> {
    return other(await first({label:"begin"}))
}
//# sourceMappingURL=untrusted.map
"#;
    fs::write(
        root.join("untrusted.map"),
        r#"{"version":3,"sources":["wrong.ts"],"mappings":"AAAA"}"#,
    )
    .unwrap();
    fs::write(&app, source).unwrap();
    fs::create_dir(root.join("local")).unwrap();
    fs::write(
        root.join("local/one.ts"),
        "import {read as second} from 'local/two'\nexport function other(label:string){return second({label})}",
    ).unwrap();
    fs::write(
        root.join("app.contract"),
        r#"component App:
  resource result = lookup() as shape string else empty()
  view:
    text "Demo"
"#,
    )
    .unwrap();
    let (plan, source_map) = contract::compile_path_mapped(&root.join("app.contract")).unwrap();
    let (_, m) = prepare_with_direct(
        &root,
        &app,
        source.as_bytes().to_vec(),
        &["lookup".into()],
        None,
        &plan,
        &source_map,
        &mut |p| p.canonicalize(),
        None,
        None,
        None,
    )
    .unwrap();
    let text = std::str::from_utf8(&m.assets[&m.asset_path]).unwrap();
    let mut maps = PrivateMaps::default();
    let (_, mapped) = prepare_with_direct(
        &root,
        &app,
        source.as_bytes().to_vec(),
        &["lookup".into()],
        None,
        &plan,
        &source_map,
        &mut |p| p.canonicalize(),
        Some(&mut maps),
        None,
        None,
    )
    .unwrap();
    assert_eq!(m.assets, mapped.assets);
    assert_eq!(maps.len(), 1);
    let entry = &maps[&m.asset_path];
    assert_eq!(
        entry["sha256"],
        format!("{:x}", Sha256::digest(text.as_bytes()))
    );
    let map = &entry["map"];
    assert!(map.get("sourcesContent").is_none());
    assert!(!map.to_string().contains("wrong.ts"));
    let sources = map["sources"].as_array().unwrap();
    for path in ["local/one.ts", "node_modules/local/one.ts"] {
        assert!(sources.iter().any(|s| s == path), "{sources:?}");
    }
    let verify = r#"
import { SourceMap } from 'node:module';
import assert from 'node:assert/strict';
const js = process.argv[1], source = process.argv[2], sm = new SourceMap(JSON.parse(process.argv[3]));
const lines = js.slice(0, js.indexOf('"begin"')).split('\n');
const entry = sm.findEntry(lines.length-1, lines.at(-1).length);
assert.equal(entry.originalSource, "app.ts");
assert.equal(entry.originalLine, 4);
assert.equal(entry.originalColumn, source.split('\n')[4].indexOf('"begin"'));
"#;
    let verify = std::process::Command::new("bun")
        .args(["-e", verify, text, source, &map.to_string()])
        .output()
        .unwrap();
    assert!(
        verify.status.success(),
        "{}",
        String::from_utf8_lossy(&verify.stderr)
    );
    let mut bound = Plan::new(&plan);
    bound.facts.app_module = m.clone();
    let loader = runtime(&bound).replace(
        &format!("import({})", quote(&format!("/{}", m.asset_path))),
        "(++imports,Promise.resolve({bind}))",
    );
    let check = r#"
let imports=0;
function session(prefix) {
    const $modReady=Promise.resolve({
        call(pkg,op,[{label}]) { return label + "/" + prefix + "/" + pkg + "/" + op; }
    });
    LOAD
    return Promise.all([$appLoad(),$appLoad()]);
}
const sessions=[session("a"),session("b")];
if(imports)throw Error("Import started on the session stack");
const [[a,again],[b]]=await Promise.all(sessions);
if(imports!==2||a===again)throw Error("Share one import per session and bind each call separately");
if(await a.lookup() !== "begin/a/local/one/read/a/local/two/read" ||
   await b.lookup() !== "begin/b/local/one/read/b/local/two/read") throw Error("incorrect provider");
let finish,started,observed;
const first=new Promise(resolve=>{finish=resolve});
const called=new Promise(resolve=>{started=resolve});
const calls=[];
const $modReady=Promise.resolve({call(pkg,op,args,signal){
  calls.push(pkg); observed=signal; started(); return first;
}});
const resources=[{seq:1,pending:true}]; let hidden=false;
LOAD
$appPending.push([0,1,"lookup",[],null]);
appEsmRelease();
await called;
resources[0].seq=2;
appEsmRelease();
finish("late");
await Bun.sleep(1);
if(!observed?.aborted||calls.length!==1)throw Error("retired resource called a provider again");
"#.replace("LOAD",&loader);
    crate::tests::run_js(&format!("{text}\n{check}"));
    // A session whose app.ts imports no package loads it as late, and so does its data actor.
    bound.facts.app_module.local_imports = false;
    let actor = serde_json::json!({"dataActor": {"sources": ["other"]}});
    for client in [None, Client::read(&actor, &root).unwrap()] {
        bound.facts.app_module.client = client;
        let loader = runtime(&bound).replace(
            &format!("import({})", quote(&format!("/{}", m.asset_path))),
            "(++imports,Promise.resolve({create:()=>({})}))",
        );
        crate::tests::run_js(&format!(
            r#"let imports=0;
const r=new EventTarget(),addEventListener=()=>{{}};
{loader}
const loads=[$appLoad('lookup'),$appLoad('lookup')];
if(imports)throw Error('Import started on the session stack');
await Promise.all(loads);
if(imports!==1)throw Error('Share one import: '+imports);"#
        ));
    }
    let wrong = source.replace("\"begin\"", "123");
    fs::write(&app, &wrong).unwrap();
    let Err(Refused::App(why)) = prepare_with_direct(
        &root,
        &app,
        wrong.into_bytes(),
        &["lookup".into()],
        None,
        &plan,
        &source_map,
        &mut |p| p.canonicalize(),
        None,
        None,
        None,
    ) else {
        panic!("expected the wrong argument type to fail")
    };
    assert!(why.contains("app.ts") && why.contains("number"), "{why}");
}

/// The page's own door takes the text that a plan has for bytes.
#[test]
fn a_page_passes_bytes_to_an_app_module_as_text() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let source = "import {echo} from 'local/one'
export async function lookup(): Promise<string> {
    const data = await echo({data: new Uint8Array([0, 254, 255, 7])});
    return `${data instanceof Uint8Array} ${data.join('-')}`;
}
";
    std::fs::create_dir_all(root.join("modules/one/web")).unwrap();
    for (name, text) in [
        ("app.json", r#"{"app":{"id":"example.echo","name":"Echo"},"packages":["local/one"]}"#),
        ("modules/one/module.contract", "module:\n  async echo(data: bytes) -> bytes\n"),
        ("modules/one/web/index.mjs", "export async function echo(){}"),
        ("app.ts", source),
        ("app.contract", "component App:\n  resource result = lookup() as shape string else empty()\n  view:\n    text \"Demo\"\n"),
    ] {
        std::fs::write(root.join(name), text).unwrap();
    }
    let (plan, source_map) = contract::compile_path_mapped(&root.join("app.contract")).unwrap();
    let (_, module) = prepare_with_direct(
        &root,
        &root.join("app.ts"),
        source.into(),
        &["lookup".into()],
        None,
        &plan,
        &source_map,
        &mut |p| p.canonicalize(),
        None,
        None,
        None,
    )
    .unwrap();
    let text = std::str::from_utf8(&module.assets[&module.asset_path]).unwrap();
    let check = r#"
const app = bind(async (id, op, args) => {
    if (id + op + JSON.stringify(args) !== 'local/oneecho{"data":"AP7/Bw=="}') throw Error(JSON.stringify(args));
    return args.data;
});
if (await app.lookup() !== "true 0-254-255-7") throw Error(await app.lookup());
"#;
    crate::tests::run_js(&format!("{text}\n{check}"));
}

#[test]
fn a_standard_package_import_calls_the_module_the_page_loads() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
    let package = format!("{}/location", "@exact");
    write(
        "app.json",
        &r#"{"app":{"id":"example.near","name":"Near"},"packages":["PACKAGE"],"grants":["geolocation"]}"#
            .replace("PACKAGE", &package),
    );
    let source = r#"import {getCurrentPosition} from 'PACKAGE'
export async function near():Promise<string> {
  const place = await getCurrentPosition()
  return place.coords === undefined ? place.status : "coords"
}
"#
    .replace("PACKAGE", &package);
    write("app.ts", &source);
    write(
        "app.contract",
        r#"component App:
  resource result = near() as shape string else empty()
  view:
    text "Demo"
"#,
    );
    let (plan, source_map) = contract::compile_path_mapped(&root.join("app.contract")).unwrap();
    let (_, m) = prepare_with_direct(
        &root,
        &root.join("app.ts"),
        source.into(),
        &["near".into()],
        None,
        &plan,
        &source_map,
        &mut |p| p.canonicalize(),
        None,
        None,
        None,
    )
    .unwrap();
    let text = std::str::from_utf8(&m.assets[&m.asset_path]).unwrap();
    let check = r#"
const app = bind((pkg, op) => Promise.resolve({status: pkg + "." + op, coords: null}));
if (await app.near() !== "location.getCurrentPosition") throw Error(await app.near());
const refused = await bind(async () => ({error: "GRANT_DENIED"})).near().catch(e => e.code);
if (refused !== "GRANT_DENIED") throw Error("a refusal arrived as a result: " + refused);
"#;
    crate::tests::run_js(&format!("{text}\n{check}"));
}

#[test]
fn the_turn_releases_its_jobs_beside_an_account_runtime() {
    let compiled = contract::compile(
        r#"component App:
  state label = "release();"
  resource hello = greet(label) as shape string else empty()
  action clear:
    label = ""
  task expiry when label == "release();":
    after(50, clear)
  view:
    text hello
"#,
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.app_module.exports.insert("greet".into());
    let account = "function accountFenceTurn(){release();}";
    let mut runtime = crate::mutation::plan_transaction(&plan);
    runtime.patch("/*account.runtime*/", account).unwrap();
    let runtime =
        crate::resource::sources::wire(&plan, runtime, &Default::default(), false, false).unwrap();
    let runtime = crate::admission::clock::wire(&plan, runtime, false, false, false).unwrap();
    let runtime = wire(&plan, runtime, true).unwrap();
    assert!(runtime.contains(account));
    assert!(runtime.contains(r#""release();""#));
    assert_eq!(
        runtime
            .matches("release();$appPending=saved?.jobs??[];")
            .count(),
        1
    );
}

fn admit(source: &str) -> Result<String, String> {
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_parser::Parser::new(&allocator, source, SourceType::ts()).parse();
    assert!(parsed.diagnostics.is_empty(), "{source}");
    let semantic = oxc_semantic::SemanticBuilder::new()
        .with_build_nodes(true)
        .build(&parsed.program)
        .semantic;
    let link = |_: &str, _: Vec<String>| Ok("./m1.mjs".to_owned());
    transpile_and_admit(
        &semantic,
        &Default::default(),
        Default::default(),
        false,
        link,
        None,
    )
    .map(|m| m.0)
}

#[test]
fn types_are_erased_wherever_typescript_allows_them() {
    let mut wrong = Vec::new();
    for (source, js) in [
        // Without its `;`, the first line would go on into the second.
        ("let a = b\ntype T = { x: number }\n[a].map(f)", "let a = b\n;\n[a].map(f)"),
        ("interface I { x: number } g()", "; g()"),
        ("if (a) { type T = 1; interface I {} }", "if (a) { ; ; }"),
        ("switch (a) { case 1: type T = 1; g() }", "switch (a) { case 1: ; g() }"),
        ("const h = <T,>(x: T): T => { type U = T; return x as U }", "const h = (x) => { ; return x }"),
        ("const h = async (x?: string): Promise<void> => {}", "const h = async (x) => {}"),
        ("function h(x: string): string; function h(x: any) { return x }", "; function h(x) { return x }"),
        ("let a!: number", "let a"),
        ("class A<T> extends B<T> implements C, D { m(): void { type U = T } }", "class A extends B { m() { ; } }"),
        ("abstract class A { abstract m(): void; abstract x: number; n() {} }", " class A { ; ; n() {} }"),
        ("class A { m(x: string): void; m(x: any) {} o?(): void }", "class A { ; m(x) {} ; }"),
        ("class A { private static readonly x: number = 1; y?: string; z!: string }", "class A {  static  x = 1; y; z }"),
        ("class A { [key: string]: unknown; declare x: number; protected get y(): number { return 1 } }", "class A { ; ;  get y() { return 1 } }"),
        ("return class extends abstractBase { m(): void {} }", "return class extends abstractBase { m() {} }"),
        ("const h = () => <T>{ a: 1 }", "const h = () => ({ a: 1 })"),
        ("class A { private = 1; readonly() {} public override async m() {} }", "class A { private = 1; readonly() {}   async m() {} }"),
    ] {
        let got = admit(&format!("export function f() {{ {source} }}"));
        if got != Ok(format!("export function f() {{ {js} }}")) {
            wrong.push(format!("{source}\n  {got:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let overloaded =
        "export function f(x: string): string;\nexport function f(x: any) { return x }";
    assert_eq!(
        admit(overloaded).unwrap(),
        ";\nexport function f(x) { return x }"
    );
    for source in [
        "enum E { A }",
        "class A { constructor(private x: number) {} }",
    ] {
        let refused = admit(&format!("export function f() {{ {source} }}")).unwrap_err();
        assert!(
            refused.contains("such as an enum or a parameter property"),
            "{refused}"
        );
    }
}

#[test]
fn a_top_level_const_can_read_the_consts_above_it() {
    let source = "const A = 40;\nexport const B = 7500, C = A * B;\nexport const D = Object.freeze({c: C, d: `${A}`});";
    assert!(admit(source).unwrap().contains("C = A * B"));
    for source in [
        "export const C = A * 2;\nconst A = 40;",
        "import {A} from './k';\nexport const C = A * 2;",
        "function A() {}\nexport const C = A;",
    ] {
        let refused = admit(source).unwrap_err();
        assert!(
            refused.contains("reads `A`, which is not a const declared above it"),
            "{refused}"
        );
    }
    let refused = admit("export const A = [1];\nexport const C = A;").unwrap_err();
    assert!(refused.contains("mutable collection"), "{refused}");
}

#[test]
fn seeded_grants_take_the_same_expressions_as_every_other_host() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let write = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
    write("app.json", r#"{"app":{"id":"example.now","name":"Now"}}"#);
    write(
        "app.contract",
        "component App:\n  resource at = now() as shape number\n  view:\n    text \"Demo\"\n",
    );
    let (plan, source_map) = contract::compile_path_mapped(&root.join("app.contract")).unwrap();
    let admit = |constants: &str| {
        let source =
            format!("{constants}\nexport function now(): number {{ return Date.now(); }}\n");
        write("app.ts", &source);
        prepare_with_direct(
            &root,
            &root.join("app.ts"),
            source.into(),
            &["now".into()],
            None,
            &plan,
            &source_map,
            &mut |p| p.canonicalize(),
            None,
            None,
            None,
        )
        .map(|_| ())
        .map_err(|refused| match refused {
            Refused::App(why) => why,
            Refused::Located(refusal) => refusal.message,
            Refused::Tools(error) => error.to_string(),
        })
    };
    for constants in [
        "export const grants = [\"clock\", \"crypto.random\"].join(\"\\n\");",
        "const api = \"https://a.test\";\nexport const grants = `clock\\n` + [`net.fetch ${api}`].join();",
        "export const grants = [\"clock\"].join();\nconst again = grants;",
    ] {
        assert_eq!(admit(constants), Ok(()), "{constants}");
    }
    // No other constant can call `join`, and one that `grants` names is no exception.
    for (constants, reason) in [
        (
            "export const lines = [\"clock\"].join();",
            "stateful initializer",
        ),
        (
            "const lines = [\"clock\"].join();\nexport const grants = lines;",
            "standalone export const",
        ),
    ] {
        let refused = admit(constants).unwrap_err();
        assert!(refused.contains(reason), "{constants}: {refused}");
    }
}

#[test]
fn unchanged_owned_read_skips_copying_its_list_but_forcing_still_copies() {
    let compiled = contract::compile(
        r#"component App:
  state names = ["elm", "ash"]
  resource label = describe(names) as shape string
  view:
    text label
"#,
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.app_module = AppModule::owned(vec!["describe".into()], None);
    let source = resource_row(&plan, &plan.resources[0]).unwrap();
    let check = r#"
const forced=new Set(), names=['elm','ash'];
let copies=0,s0=names;
names.slice=function(){copies++;return [...this]};
appEsmSync();
$appPending[0][3][0].reverse();
if(appEsmSync()||copies!==1)throw Error('copied a stable list '+copies);
forced.add(0);
appEsmSync();
if($appPending[0][3][0][0]!=='elm'||copies!==2)throw Error('reused a call argument');
forced.clear();
s0=[...names];
if(appEsmSync())throw Error('restarted an equal request');
const prior={...resources[0]};
s0=['oak'];
if(!appEsmSync()||$appPending[0][3][0][0]!=='oak')throw Error('missed a new list');
resources[0]=prior;
if(!appEsmSync())throw Error('a refused turn poisoned the next read');
resources[0].gate=()=>false;
appEsmSync();
resources[0].gate=()=>true;
if(!appEsmSync())throw Error('lost the read after reopening');
"#;
    crate::tests::run_js(&format!(
        "const r=new EventTarget(),resources=[{source}];{}{check}",
        runtime(&plan)
    ));
}

#[test]
fn keyed_sources_copy_lists_only_for_new_inputs_or_refreshes() {
    let compiled = contract::compile(
        r#"component App:
  state names = ["elm", "ash"]
  resource labels = describe(name, names) for name in names key=name as shape string
  view:
    text labels.join(",")
"#,
    )
    .unwrap();
    let mut plan = Plan::new(&compiled);
    plan.facts.app_module = AppModule::owned(vec!["describe".into()], None);
    let row = resource_row(&plan, &plan.resources[0]).unwrap();
    let template = crate::mutation::plan_transaction(&plan);
    let wired =
        crate::resource::sources::wire(&plan, template, &Default::default(), false, false).unwrap();
    let gates = &wired
        [wired.find("function resourceKey(").unwrap()..wired.find("function commitView(").unwrap()];
    let equal = crate::bindings::EQUALITY;
    let check = r#"
const forced=new Set(),$appPending=[];
let $appSeq=0,s0=['elm','ash'],copies=0;
const count=function(){copies++;return [...this]};
s0.slice=count;
gates();
if(copies!==2||$appPending.length!==2)throw Error('duplicate copies');
$appPending[0][3][1].reverse();
gates();
s0=[...s0];s0.slice=count;
gates();
if(copies!==2)throw Error('copied an unchanged list');
forced.add(0);
gates();
if(copies!==4||$appPending[2][3][1][0]!=='elm')throw Error('lost a refresh');
s0=['elm','oak'];
gates();
if($appPending.length!==6||$appPending[4][3][1][1]!=='oak')throw Error('missed edit');
s0=['oak','elm','oak'];
gates();
const [oak,elm,again]=resources[0].members;
if(oak!==again||oak===elm||$appPending.length!==8)throw Error('reordered keys');
resources[0].gate=()=>false;
gates();
s0=[...s0];s0.slice=count;
copies=0;
gates();
forced.add(0);
gates();
if(copies||$appPending.length!==8)throw Error('copied a list for a closed gate');
resources[0].gate=()=>true;
gates();
if(copies!==2||$appPending.length!==10)throw Error('missed reopening');
s0=[];
gates();
if(resources[0].members.length||$appPending.length!==10)throw Error('empty list');
"#;
    crate::tests::run_js(&format!("const resources=[{row}];{equal}{gates}{check}"));
}
