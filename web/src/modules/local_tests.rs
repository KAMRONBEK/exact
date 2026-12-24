use std::{fs, path::Path};

fn build_pair(root: &Path, stamp: &str) -> std::path::PathBuf {
    let app = root.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.widgets","name":"Widgets"},"packages":["local/one","local/two","local/unused"],"grants":["media.camera","media.microphone"]}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"use read as left, meter-view as left-meter from "local/one"
use read as right, meter-view as right-meter from "local/two"

component App:
  state last = "Waiting"
  action sample:
    left(label="L")
    right(label="R")
    left-meter.focus(target="first")
  action accepted(value: string):
    last = value
  view:
    column:
      left-meter id="first" label="L" changed=accepted height=60
      Meter(prefix="R")
      button "Sample" press=sample
      text last
component Meter(prefix: string):
  state latest = ""
  action accepted(value: string):
    latest = prefix + value
  view:
    column:
      right-meter label=prefix changed=accepted height=60
      text latest
"#,
    )
    .unwrap();
    for slug in ["one", "two", "unused"] {
        let dir = app.join("modules").join(slug);
        fs::create_dir_all(dir.join("web")).unwrap();
        fs::write(dir.join("module.contract"), "module:\n  async read(label: string) -> unit\n  view meter-view:\n    prop label: string\n    event changed(value: string)\n    command focus() once\n").unwrap();
        if slug != "two" {
            let capability = if slug == "one" {
                "media.microphone"
            } else {
                "media.camera"
            };
            let file = dir.join("module.contract");
            let src = fs::read_to_string(&file).unwrap();
            fs::write(
                file,
                src.replace("module:", &format!("module:\n  requires {capability}")),
            )
            .unwrap();
        }
        let suffix = if slug == "one" { stamp } else { "stable" };
        fs::write(
            dir.join("web/helper.ts"),
            format!("export const prefix: string = '{slug}-{suffix}';"),
        )
        .unwrap();
        fs::write(
            dir.join("web/index.ts"),
            r#"import { label as chart } from 'charting';
import { prefix } from './helper';
export function read({label}: {label: string}) { document.title += prefix + label }
export const roster = {"meter-view": {view: class {
  constructor({element,props,events}) {
    const button = document.createElement("button")
    button.textContent = chart(prefix + props.label)
    button.onclick = () => events.emit("changed", prefix + props.label)
    element.appendChild(button)
    this.button=button
  }
  command(name) { if(name==="focus") this.button.focus() }
}}}
"#,
        )
        .unwrap();
    }
    // An installed JavaScript dependency has no implicit Contract entry.
    let library = app.join("node_modules/charting");
    fs::create_dir_all(&library).unwrap();
    fs::write(
        app.join("package.json"),
        r#"{"dependencies":{"charting":"1.0.0"}}"#,
    )
    .unwrap();
    fs::write(
        library.join("package.json"),
        r#"{"name":"charting","version":"1.0.0","main":"index.js"}"#,
    )
    .unwrap();
    fs::write(
        library.join("index.js"),
        "export const label = x => 'chart:' + x",
    )
    .unwrap();
    let out = root.join(stamp);
    let result = crate::build(&crate::Build {
        app,
        out: out.clone(),
        development: false,
        fragment: None,
    });
    assert_eq!(
        result.verdict,
        exact_op::Verdict::Pass,
        "{:?}",
        result.findings
    );
    out
}

#[test]
fn local_views_and_calls_pin_only_the_reached_packages_and_their_dependencies() {
    let tmp = tempfile::tempdir().unwrap();
    let first = build_pair(tmp.path(), "first");
    let second = build_pair(tmp.path(), "second");
    let asset = |out: &Path, slug: &str| {
        let dir = out.join("exact-pkg/local").join(slug);
        let files = fs::read_dir(dir)
            .unwrap()
            .map(|d| d.unwrap().file_name())
            .collect::<Vec<_>>();
        assert_eq!(files.len(), 1);
        files[0].clone()
    };
    for out in [&first, &second] {
        assert!(!out.join("exact-pkg/local/unused").exists());
        let html = fs::read_to_string(out.join("index.html")).unwrap();
        // The provider sends one string to both handlers. The second
        // handler also reads its child's prefix at the binding site.
        assert_eq!(html.matches(r#"moduleArgs:["string"]"#).count(), 2);
        assert!(html.contains("sha256-"));
        assert!(!html.contains("media.camera"));
        assert!(html.contains("media.microphone"));
        for slug in ["one", "two"] {
            assert!(html.contains(&format!("local-s3-{slug}-meter-view")));
            assert!(html.contains(asset(out, slug).to_str().unwrap()));
        }
    }
    assert_ne!(asset(&first, "one"), asset(&second, "one"));
    assert_eq!(asset(&first, "two"), asset(&second, "two"));
}

#[test]
fn session_carries_a_value_a_stream_and_a_read_keyed_by_its_input() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let app = root.join("live");
    fs::create_dir_all(app.join("modules/meter/web")).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"test.live","name":"Live"},"packages":["local/meter"]}"#,
    )
    .unwrap();
    fs::write(
        app.join("modules/meter/module.contract"),
        "module:\n  value ready: boolean\n  stream samples: string lossless(10)\n  read describe(input: string) -> string\n",
    )
    .unwrap();
    fs::write(
        app.join("modules/meter/web/index.mjs"),
        r#"export const ready = true;
export async function describe({input}) { return input; }
export async function* samples({signal}) {
  yield "first";
  await new Promise(resolve => setTimeout(resolve, 100));
  yield "second";
  await new Promise(resolve => signal.addEventListener("abort", resolve, {once:true}));
  document.title = "retired";
  yield "late";
}"#,
    )
    .unwrap();
    fs::write(
        app.join("app.contract"),
        r#"use ready, samples, describe from "local/meter"
component App:
  state shown = true
  resource available = ready() as shape bool
  resource last = samples() when shown as shape string else empty()
  resource label = describe(input=last) as shape string
  action stop:
    shown = false
  view:
    column:
      text (available ? label : "pending")
      button "Stop" press=stop
"#,
    )
    .unwrap();
    let out = root.join("feed");
    let result = crate::build(&crate::Build {
        app,
        out: out.clone(),
        development: false,
        fragment: None,
    });
    assert_eq!(
        result.verdict,
        exact_op::Verdict::Pass,
        "{:?}",
        result.findings
    );
    let html = fs::read_to_string(out.join("index.html")).unwrap();
    assert!(html.contains("moduleSample"));
    assert!(html.contains("function familyRows("));
    assert!(html.contains("request:args=>moduleRequest("));
}

#[test]
fn local_view_ignores_unrelated_dependencies_in_parent_and_app_package_json() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let probe = root.join("probe");
    fs::create_dir_all(probe.join("modules/meter/web")).unwrap();
    fs::write(
        root.join("package.json"),
        r#"{"name":"parent","dependencies":{"tiny":"1.0.0"}}"#,
    )
    .unwrap();
    fs::write(
        probe.join("app.json"),
        r#"{"name":"Probe","app":{"id":"org.exact.probe","name":"Probe"},"packages":["local/meter"]}"#,
    )
    .unwrap();
    let source = "use meter-view from \"local/meter\"\ncomponent App:\n  view:\n    meter-view label=\"One\" width=100 height=80\n";
    let entry = probe.join("app.contract");
    fs::write(&entry, source).unwrap();
    fs::write(
        probe.join("modules/meter/module.contract"),
        "module:\n  view meter-view:\n    prop label: string\n",
    )
    .unwrap();
    fs::write(
        probe.join("modules/meter/web/index.mjs"),
        "export const roster={\"meter-view\":{view:class{constructor({element,props}){element.textContent=props.label}}}};\n",
    )
    .unwrap();

    // Parent package.json with an unrelated dependency must not break check or build.
    let findings = crate::check_source(&entry, source);
    assert!(findings.is_empty(), "{findings:?}");
    let out = root.join("out-parent");
    let result = crate::build(&crate::Build {
        app: probe.clone(),
        out: out.clone(),
        development: false,
        fragment: None,
    });
    assert_eq!(
        result.verdict,
        exact_op::Verdict::Pass,
        "{:?}",
        result.findings
    );
    let html = fs::read_to_string(out.join("index.html")).unwrap();
    assert!(html.contains("local-s5-meter-meter-view"), "{html}");

    // Creating node_modules/tiny beside the parent manifest also keeps passing.
    fs::create_dir_all(root.join("node_modules/tiny")).unwrap();
    fs::write(
        root.join("node_modules/tiny/package.json"),
        r#"{"name":"tiny","version":"1.0.0"}"#,
    )
    .unwrap();
    let findings = crate::check_source(&entry, source);
    assert!(findings.is_empty(), "{findings:?}");

    // An uninstalled dependency in the app's own package.json keeps its watch sentinel
    // while web check and build skip absent watch paths cleanly.
    fs::write(
        probe.join("package.json"),
        r#"{"name":"probe","dependencies":{"tiny":"1.0.0"}}"#,
    )
    .unwrap();
    let findings = crate::check_source(&entry, source);
    assert!(findings.is_empty(), "{findings:?}");
    let result = crate::build(&crate::Build {
        app: probe.clone(),
        out: root.join("out-own-dep"),
        development: false,
        fragment: None,
    });
    assert_eq!(
        result.verdict,
        exact_op::Verdict::Pass,
        "{:?}",
        result.findings
    );

    // A hoisted plain-JS dependency in an enclosing npm workspace must not leak an outside-app
    // manifest into web publication inputs.
    fs::write(
        root.join("package.json"),
        r#"{"name":"parent","workspaces":["probe"],"dependencies":{"tiny":"1.0.0"}}"#,
    )
    .unwrap();
    let findings = crate::check_source(&entry, source);
    assert!(findings.is_empty(), "{findings:?}");
    let result = crate::build(&crate::Build {
        app: probe,
        out: root.join("out-workspace-hoisted-js"),
        development: false,
        fragment: None,
    });
    assert_eq!(
        result.verdict,
        exact_op::Verdict::Pass,
        "{:?}",
        result.findings
    );
}

#[test]
fn local_ids_publish_the_same_wire_types_as_strings() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let dir = app.join("modules/cards");
    fs::create_dir_all(&dir).unwrap();
    fs::write(app.join("app.json"), r#"{"packages":["local/cards"]}"#).unwrap();
    let api = |ty: &str| {
        let source = format!(
            "type Card = {{ key: {ty} }}
module:
  async read(key: {ty}) -> option<{ty}[4]>
  value selected: {ty}
  stream picks: {ty} latest-value
  view card-panel:
    prop card: {ty}
    event picked(key: {ty})
    command select(key: {ty}) once
"
        );
        fs::write(dir.join("module.contract"), source).unwrap();
        let schema = exact_module_schema::local::interface(app, "local/cards").unwrap();
        super::local::provider_api(&schema)
    };
    assert_eq!(api("Id<Card>"), api("string"));
}

#[test]
fn local_reads_keep_literal_arguments_scalar_and_check_page_inputs() {
    use crate::resource::sources;
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let dir = app.join("modules/cards");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"test.cards","name":"Cards"},"packages":["local/cards"]}"#,
    )
    .unwrap();
    fs::write(
        dir.join("module.contract"),
        "module:\n  read lookup(key: number) -> number\n",
    )
    .unwrap();
    let compile = |pages: &str| {
        let entry = app.join("app.contract");
        fs::write(
            &entry,
            format!(
                r#"use lookup from "local/cards"
component App:
  resource first = lookup(key=7) as shape number
  {pages}
  view:
    text first.toString()
"#
            ),
        )
        .unwrap();
        contract::compile_path(&entry).unwrap()
    };
    let plain = compile("");
    assert!(!sources::keyed(&crate::plan::Plan::new(&plain)));
    let compiled = compile("resource feed = lookup(key=cursor ?? 1) pages cursor: number next n => some(n) limit 3 as shape number");
    let mut plan = crate::plan::Plan::new(&compiled);
    plan.facts.modules.ops.insert("lookup".into(), 0);
    let first = super::local::resource_row(&plan, &plan.resources[0]).unwrap();
    let feed = sources::paginated_row(&plan, &plan.resource_pages[0]).unwrap();
    let check = r#"
function moduleRequest(pkg,op,[options]){
  if(pkg!=="local/cards"||op!=="lookup")throw Error("wrong binding");
  return options.key;
}
if(first.request(first.inputs())!==7||feed.request(null)!==1||feed.request(4)!==4)
  throw Error("wrong cursor");
for(const run of [()=>first.request([[Infinity]]),()=>feed.request(NaN)]){
  let refusal;
  try{run()}catch(e){refusal=e.message}
  if(refusal!=="source argument is not finite")throw Error("unchecked argument");
}
"#;
    let script = format!(
        "{}const first={first},feed={feed};{check}",
        sources::page_helpers(false)
    );
    let output = crate::tests::bun::run(&script);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn a_routed_local_read_is_keyed_only_without_a_route_session() {
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/local-read");
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("app");
    for file in [
        "app.json",
        "modules/cards/module.contract",
        "modules/cards/web/index.mjs",
    ] {
        let to = app.join(file);
        fs::create_dir_all(to.parent().unwrap()).unwrap();
        fs::copy(fixture.join(file), to).unwrap();
    }
    let publish = |name: &str, source: &str| {
        fs::write(app.join("app.contract"), source).unwrap();
        let out = tmp.path().join(name);
        let result = crate::build(&crate::Build {
            app: app.clone(),
            out: out.clone(),
            development: false,
            fragment: None,
        });
        assert_eq!(
            result.verdict,
            exact_op::Verdict::Pass,
            "{:?}",
            result.findings
        );
        fs::read_to_string(out.join("index.html")).unwrap()
    };
    let source = fs::read_to_string(fixture.join("app.contract")).unwrap();
    // The session compares each request, and its guards index the declared resources.
    let session = publish("session", &source);
    assert!(session.contains("function routeGates(){for"));
    assert!(!session.contains("familyRows"));
    // Without a guard or a link, a second address still opens above the first, so its page has
    // a session that covers the one below.
    let two = source
        .replace(" pending=Waiting", "")
        .replace("    when session else redirect home\n", "")
        .replace("      link \"Cards\" href=\"/cards\"\n", "")
        .replace("\" Home\n", "\" Home render=build\n")
        .replace("\" Cards\n", "\" Cards render=build\n")
        .replace("notfound Missing", "notfound Missing render=build")
        .replace(
            "component Waiting:\n  view:\n    text \"Waiting\" testId=\"screen\"\n",
            "",
        )
        .replace("text url", "text \"Missing\"");
    let covers = publish("two", &two);
    assert!(covers.contains("function routeGates(){for"));
    assert!(!covers.contains("familyRows"));
    // A page that shows the top visit alone covers none and has no session, so the read compares
    // its own arguments.
    let top = two
        .split_once("component Home:")
        .unwrap()
        .0
        .replace(" Home render", " render")
        .replace(" Cards render", " render")
        .replace(" Missing render", " render")
        .replace("outlet", "text top(nav).name testId=\"screen\"");
    let still = publish("top", &top);
    assert!(!still.contains("routeGates"));
    assert!(still.contains("function familyRows("));
}

/// A module's view presses with an object of its own, which an action can cancel like an event.
#[test]
fn an_action_can_cancel_the_press_of_a_modules_view() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("app");
    fs::create_dir_all(app.join("modules/web")).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"name":"Map","app":{"id":"dev.exact.map","name":"Map"},"modules":["map-view"]}"#,
    )
    .unwrap();
    fs::write(app.join("modules/web/index.js"), "export const abi = 1; export const roster = { 'map-view': {} }; export function create(tag, el) { return { el }; }").unwrap();
    let source = "component App:\n  state n = 0\n  action tap:\n    n = n + 1\n    preventDefault()\n  view:\n    column:\n      map-view role=\"button\" tabindex=0 aria-label=\"Map\" press=tap width=300 height=200\n      text n\n";
    let page = |source: &str, out: &str| {
        fs::write(app.join("app.contract"), source).unwrap();
        crate::tests::publish(&app, &tmp.path().join(out))
    };
    let html = page(source, "cancel");
    let start = html.find("function $modDispatch(").unwrap();
    let end = start + html[start..].find("function $modMountView(").unwrap();
    let script = format!(
        "{}let pressed=0;$modDispatch({{_modEvents:{{press(e){{e.stopPropagation();e.preventDefault();pressed++}}}}}},'press');if(!pressed)throw Error('no press');",
        &html[start..end]
    );
    let run = std::process::Command::new("node")
        .args(["-e", &script])
        .output()
        .unwrap();
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let plain = page(
        &source.replace("preventDefault", "stopPropagation"),
        "plain",
    );
    assert!(!plain.contains("preventDefault(){}"));
}
