use std::{fs, path::Path};

fn build_pair(root: &Path, stamp: &str) -> std::path::PathBuf {
    let app = root.join("app");
    fs::create_dir_all(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"example.widgets","name":"Widgets"},"packages":["local/one","local/two","local/unused"],"grants":["media.camera","media.microphone","storage.files"]}"#,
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
                "media.microphone\n  requires storage.files"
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
    crate::tests::publish(&app, &out);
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
        // No command of this app answers, so its module host keeps nothing of the answers' code.
        let host = crate::tests::addressed(out, "exact-modules.*.mjs").unwrap();
        let host = fs::read_to_string(host).unwrap();
        assert!(host
            .contains("throw Error(\"unknown view command\");\n      return s.instance.command("));
        assert!(host.contains("Error(\"missing or ambiguous view command target\");"));
        assert!(host.contains("Error(\"view command target retired or hidden\");"));
        assert!(!html.contains("targetGone"));
        assert!(!html.contains("media.camera"));
        assert!(html.contains("media.microphone"));
        assert!(html.contains(r#""local/one":{"appId":"example.widgets"}"#));
        assert!(!html.contains(r#""local/two":{"appId""#));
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
    let html = crate::tests::publish(&app, &out);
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
    let html = crate::tests::publish(&probe, &out);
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
    crate::tests::publish(&probe, &root.join("out-own-dep"));

    // A hoisted plain-JS dependency in an enclosing npm workspace must not leak an outside-app
    // manifest into web publication inputs.
    fs::write(
        root.join("package.json"),
        r#"{"name":"parent","workspaces":["probe"],"dependencies":{"tiny":"1.0.0"}}"#,
    )
    .unwrap();
    let findings = crate::check_source(&entry, source);
    assert!(findings.is_empty(), "{findings:?}");
    crate::tests::publish(&probe, &root.join("out-workspace-hoisted-js"));
}

#[test]
fn the_standard_map_needs_no_folder_in_the_app() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("app");
    let file = |path: &str, text: &str| {
        let path = app.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    let maps = exact_module_schema::local::MAPS;
    let settings = serde_json::json!({
        "app": {"id": "example.map", "name": "Map"},
        "packages": [maps],
        "config": {maps: {"styleUrl": "/style.json"}},
    });
    file("app.json", &settings.to_string());
    file("app.contract", &format!("use Map, MapCenter from \"{maps}\"\ncomponent App:\n  view:\n    map center=MapCenter(latitude=1, longitude=2) zoom=3 width=300 height=200\n"));
    file(
        "node_modules/maplibre-gl/package.json",
        r#"{"name":"maplibre-gl","main":"index.js"}"#,
    );
    file(
        "node_modules/maplibre-gl/index.js",
        "export const stub = 7413; export default { stub };\n",
    );
    file("node_modules/maplibre-gl/dist/maplibre-gl.css", "");
    let out = tmp.path().join("out");
    crate::tests::publish(&app, &out);
    assert!(out.join("exact-pkg/local/maps").is_dir());

    // Without the SDK, the refusal gives the command for the version that the install template pins.
    fs::remove_dir_all(app.join("node_modules/maplibre-gl")).unwrap();
    let mut template = exact_module_schema::local::install::files("maps").unwrap();
    template.retain(|(name, _)| name == "package.json");
    let template: serde_json::Value = serde_json::from_str(&template[0].1).unwrap();
    let version = template["dependencies"]["maplibre-gl"].as_str().unwrap();
    let result = crate::build(&crate::tests::options(&app, &out));
    let why = format!("{:?}", result.findings);
    assert_ne!(result.exit_code, 0);
    assert!(why.contains("Could not resolve"), "{why}");
    let command = format!("(run npm install maplibre-gl@{version} in the app directory)");
    assert!(why.contains(&command), "{why}");
}

#[test]
fn a_missing_dependency_of_another_module_gives_no_map_advice() {
    let tmp = tempfile::tempdir().unwrap();
    let source = format!("import 'absent-sdk';\n{VIEWER}");
    let app = viewer(tmp.path(), &source, &[("modules/web/worker.mjs", "")]);
    let result = crate::build(&crate::tests::options(&app, &tmp.path().join("out")));
    let why = format!("{:?}", result.findings);
    assert_ne!(result.exit_code, 0);
    assert!(why.contains("absent-sdk"), "{why}");
    assert!(!why.contains("maplibre"), "{why}");
}

#[cfg(unix)]
#[test]
fn a_linked_module_publishes_its_own_files_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let file = |path: &str, text: &str| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    file("package.json", r#"{"workspaces":["apps/*"]}"#);
    file(
        "apps/probe/app.json",
        r#"{"name":"Probe","app":{"id":"org.exact.probe","name":"Probe"},"packages":["local/meter"]}"#,
    );
    file("apps/probe/app.contract", "use level from \"local/meter\"\ncomponent App:\n  resource now = level() as shape number\n  view:\n    text now.toString()\n");
    file(
        "shared/meter/module.contract",
        "module:\n  read level() -> number\n",
    );
    file(
        "shared/meter/web/index.mjs",
        "export { level } from './level.mjs';\n",
    );
    file(
        "shared/meter/web/level.mjs",
        "export const level = async () => 7411;\n",
    );
    file(
        "shared/other.mjs",
        "export const level = async () => 7412;\n",
    );
    let app = root.join("apps/probe");
    fs::create_dir(app.join("modules")).unwrap();
    std::os::unix::fs::symlink("../../../shared/meter", app.join("modules/meter")).unwrap();

    let out = root.join("out");
    crate::tests::publish(&app, &out);
    let provider = fs::read_dir(out.join("exact-pkg/local/meter"))
        .unwrap()
        .next();
    let provider = fs::read_to_string(provider.unwrap().unwrap().path()).unwrap();
    assert!(provider.contains("7411"), "{provider}");

    file(
        "shared/meter/web/index.mjs",
        "export { level } from '../../other.mjs';\n",
    );
    let findings = crate::build(&crate::tests::options(&app, &out)).findings;
    let refused = format!("{findings:?}");
    assert!(
        refused.contains("other.mjs is outside the app"),
        "{refused}"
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
    command current() -> option<{ty}> once
"
        );
        fs::write(dir.join("module.contract"), source).unwrap();
        let schema = exact_module_schema::local::interface(app, "local/cards").unwrap();
        super::local::provider_api(&schema)
    };
    assert_eq!(api("Id<Card>"), api("string"));
}

#[test]
fn a_map_publishes_its_pictures_and_may_miss_optional_fields() {
    use exact_module_schema::{local::maps, TypeRef};
    let app = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../modules/packages/maps/tests/places/app.contract");
    let compiled = contract::compile_path(&app).unwrap();
    let plan = crate::plan::Plan::new(&compiled);
    let mut images = crate::assets::map_images(&plan);
    images.sort();
    assert_eq!(images, ["assets/cafe-on.png", "assets/cafe.png"]);

    let api = super::local::provider_api(&maps::projected(maps::Level::Layers));
    let optional = serde_json::json!(TypeRef::Option {
        inner: Box::new(TypeRef::String { max_bytes: None }),
    });
    for field in ["title", "anchor"] {
        assert_eq!(api["types"]["MapMarker"][field], optional, "{field}");
    }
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
if(!pageScalarGate(first,0,false,true,[[Infinity]])||first.active||!first.failed)
  throw Error("unchecked scalar argument");
if(feed.request(NaN).refusal!=="source argument is not finite")throw Error("unchecked page argument");
"#;
    let script = format!(
        "{}const first={first},feed={feed};{check}",
        sources::page_helpers(false)
    );
    crate::tests::run_js(&script);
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
        crate::tests::publish(&app, &out)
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

/// Builds an app whose provider and `modules/web` hold these sources.
fn viewer(root: &Path, provider: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let app = root.join("app");
    for dir in ["modules/viewer/web", "modules/web/data"] {
        fs::create_dir_all(app.join(dir)).unwrap();
    }
    for (name, text) in [
        (
            "app.json",
            r#"{"app":{"id":"test.viewer","name":"Viewer"},"packages":["local/viewer"]}"#,
        ),
        (
            "app.contract",
            "use viewer-view from \"local/viewer\"\ncomponent App:\n  view:\n    viewer-view height=60\n",
        ),
        (
            "modules/viewer/module.contract",
            "module:\n  view viewer-view:\n    prop label: string = \"\"\n",
        ),
        ("modules/viewer/web/index.mjs", provider),
    ]
    .iter()
    .chain(files)
    {
        fs::write(app.join(name), text).unwrap();
    }
    app
}

fn provider(out: &Path) -> (String, String) {
    let dir = out.join("exact-pkg/local/viewer");
    let [file] = &*fs::read_dir(dir).unwrap().collect::<Vec<_>>() else {
        panic!("one provider");
    };
    let path = file.as_ref().unwrap().path();
    (
        path.file_name().unwrap().to_str().unwrap().to_owned(),
        fs::read_to_string(path).unwrap(),
    )
}

const VIEWER: &str = r#"import { moduleURL as address } from "exact:modules";
const model = () => address(`data/model.bin`);
export const roster = {"viewer-view": {view: class {
  constructor({element}) {
    this.worker = new Worker(address("worker.mjs"), {type: "module"});
    element.title = model();
  }
}}};
"#;

#[test]
fn a_provider_addresses_the_files_of_modules_web() {
    let tmp = tempfile::tempdir().unwrap();
    let files = [
        ("modules/web/worker.mjs", "postMessage(1);"),
        ("modules/web/data/model.bin", "one"),
    ];
    let app = viewer(tmp.path(), VIEWER, &files);
    let build = |name: &str| {
        let out = tmp.path().join(name);
        crate::tests::publish(&app, &out);
        let worker = crate::tests::addressed(&out, "exact-app-modules/*/worker.mjs").unwrap();
        let directory = worker.parent().unwrap();
        assert!(directory.join("data/model.bin").is_file());
        assert!(!out.join("exact-app-modules/worker.mjs").exists());
        let (file, script) = provider(&out);
        let digest = directory.file_name().unwrap().to_str().unwrap();
        assert!(script.contains(&format!("\"../../../exact-app-modules/{digest}/\"")));
        (file, script)
    };
    let first = build("first");
    // The bundler works in a new directory each time, which the script must not name.
    assert_eq!(first, build("again"));
    fs::write(app.join("modules/web/data/model.bin"), "two").unwrap();
    assert_ne!(first.0, build("second").0);

    // With an entry that the page loads, the provider and the page share one directory.
    fs::write(app.join("modules/web/index.mjs"), "export const abi = 1;").unwrap();
    let manifest = fs::read_to_string(app.join("app.json")).unwrap();
    let manifest = manifest.replace("\"packages\"", "\"modules\":[],\"packages\"");
    fs::write(app.join("app.json"), manifest).unwrap();
    build("entry");
    let directories = fs::read_dir(tmp.path().join("entry/exact-app-modules")).unwrap();
    assert_eq!(directories.count(), 1);
}

#[test]
fn a_provider_that_names_no_file_of_modules_web_is_refused() {
    let refusal = |call: &str, files: &[(&str, &str)]| {
        let tmp = tempfile::tempdir().unwrap();
        let source = VIEWER.replace("address(\"worker.mjs\")", call);
        assert_ne!(source, VIEWER);
        let app = viewer(tmp.path(), &source, files);
        let result = crate::build(&crate::tests::options(&app, &tmp.path().join("out")));
        assert_ne!(result.exit_code, 0);
        format!("{:?}", result.findings)
    };
    let files = [
        ("modules/web/worker.mjs", ""),
        ("modules/web/data/model.bin", ""),
    ];
    let constant = |name| format!("(() => {{ const file = `{name}`; return address(file); }})()");
    for call in [
        "address('work.mjs')",
        "address('../viewer/web/index.mjs')",
        &constant("work.mjs"),
    ] {
        let name = call.split(['\'', '`']).nth(1).unwrap();
        let why = refusal(call, &files);
        assert!(why.contains(name), "{why}");
        assert!(why.contains("modules/viewer/web/index.mjs"), "{why}");
        assert!(why.contains("data/model.bin, worker.mjs"), "{why}");
    }
    let why = refusal("address('worker.mjs')", &[]);
    assert!(why.contains("has no files"), "{why}");
}

#[test]
fn a_provider_addresses_the_files_that_the_app_lists() {
    let tmp = tempfile::tempdir().unwrap();
    let source = r#"import { moduleURL } from "exact:modules";
export const roster = {"viewer-view": {view: class {
  constructor({element}) {
    element.title = moduleURL("assets/words/en.wav");
  }
}}};
"#;
    let app = viewer(tmp.path(), source, &[]);
    let word = app.join("assets/words/en.wav");
    fs::create_dir_all(word.parent().unwrap()).unwrap();
    fs::write(&word, "one").unwrap();
    let build = |out: &str| crate::build(&crate::tests::options(&app, &tmp.path().join(out)));

    let why = format!("{:?}", build("unlisted").findings);
    assert!(why.contains("`assets` in app.json"), "{why}");

    let manifest = fs::read_to_string(app.join("app.json")).unwrap();
    let list = |path: &str| {
        let listed = manifest.replace(
            "\"packages\"",
            &format!("\"assets\":[{path:?}],\"packages\""),
        );
        fs::write(app.join("app.json"), listed).unwrap();
    };
    list("assets/words");
    let published = |out: &str| {
        crate::tests::publish(&app, &tmp.path().join(out));
        let file = "exact-app-modules/*/assets/words/en.wav";
        let file = crate::tests::addressed(&tmp.path().join(out), file).unwrap();
        (
            fs::read_to_string(&file).unwrap(),
            provider(&tmp.path().join(out)).0,
        )
    };
    let first = published("first");
    assert_eq!(first.0, "one");
    fs::write(&word, "two").unwrap();
    let second = published("second");
    assert_eq!(second.0, "two");
    assert_ne!(first.1, second.1, "a new file has a new address");

    let own = app.join("modules/web/assets/words/en.wav");
    fs::create_dir_all(own.parent().unwrap()).unwrap();
    fs::write(&own, "other").unwrap();
    let why = format!("{:?}", build("twice").findings);
    assert!(
        why.contains("modules/web/assets/words/en.wav has the address"),
        "{why}"
    );
    fs::remove_file(own).unwrap();

    list("assets/words/nl.wav");
    let why = format!("{:?}", build("missing").findings);
    assert!(why.contains("app.json: `assets` lists"), "{why}");
}

#[test]
fn a_name_that_changes_is_left_to_the_browser() {
    let tmp = tempfile::tempdir().unwrap();
    let source = VIEWER.replace(
        "const model",
        "let file = \"work\";\nfile += \"er.mjs\";\nexport const worker = address(file);\nconst model",
    );
    let files = [
        ("modules/web/worker.mjs", ""),
        ("modules/web/data/model.bin", ""),
    ];
    let app = viewer(tmp.path(), &source, &files);
    crate::tests::publish(&app, &tmp.path().join("out"));
}

#[test]
fn a_misspelled_import_names_the_provider_and_the_export() {
    let tmp = tempfile::tempdir().unwrap();
    let source = VIEWER.replace("moduleURL as", "moduleUrl as");
    let app = viewer(tmp.path(), &source, &[("modules/web/worker.mjs", "")]);
    let result = crate::build(&crate::tests::options(&app, &tmp.path().join("out")));
    assert_ne!(result.exit_code, 0);
    let why = &result.findings[0].message;
    for part in [
        "No matching export in \"exact:modules\" for import \"moduleUrl\"",
        "modules/viewer/web/index.mjs:1:9",
        "exact:modules exports moduleURL",
    ] {
        assert!(why.contains(part), "{why}");
    }
    assert!(!why.contains("modules.mjs"), "{why}");
}

#[test]
fn the_guide_types_module_addresses_for_an_editor() {
    let guide = Path::new(env!("CARGO_MANIFEST_DIR")).join("../modules/AUTHORING.md");
    let guide = fs::read_to_string(guide).unwrap();
    let block = |file: &str| {
        let (_, rest) = guide.split_once(&format!("`{file}`:\n\n```ts\n")).unwrap();
        rest.split_once("```").unwrap().0
    };
    let types = "modules/viewer/web/exact-modules.d.ts";
    let entry = "modules/viewer/web/index.ts";
    let tmp = tempfile::tempdir().unwrap();
    let files = [
        ("modules/web/worker.mjs", ""),
        (types, block(types)),
        (entry, block(entry)),
    ];
    let app = viewer(tmp.path(), "", &files);
    fs::remove_file(app.join("modules/viewer/web/index.mjs")).unwrap();
    crate::tests::publish(&app, &tmp.path().join("out"));

    // An editor without a project file reads the entry and what it references.
    let tools = crate::app_data::types::required(&app).unwrap();
    let check = || {
        let run = std::process::Command::new(tools.checker())
            .current_dir(&app)
            .args(["--noEmit", "--strict", "--pretty", "false"])
            .args(["--target", "ES2020", "--module", "ESNext"])
            .args([
                "--moduleResolution",
                "bundler",
                "--lib",
                "ES2020,DOM",
                entry,
            ])
            .output()
            .unwrap();
        (run.status.success(), String::from_utf8(run.stdout).unwrap())
    };
    let (passed, why) = check();
    assert!(passed, "{why}");
    let source = block(entry);
    for (from, to, code) in [
        ("{ moduleURL }", "{ moduleUrl }", "TS2724"),
        ("moduleURL(\"worker.mjs\")", "moduleURL(1)", "TS2345"),
        ("/// <reference", "// <reference", "TS2307"),
    ] {
        assert!(source.contains(from), "{from}");
        fs::write(app.join(entry), source.replace(from, to)).unwrap();
        let (passed, why) = check();
        assert!(!passed && why.contains(code), "{why}");
    }
}

#[test]
fn a_namespace_import_of_module_addresses_is_checked_too() {
    let tmp = tempfile::tempdir().unwrap();
    let source = r#"import * as files from "exact:modules";
export const kept = Object.keys(files);
export const model = files.moduleURL("data/missing.bin");
export const roster = {"viewer-view": {view: class {}}};
"#;
    let app = viewer(tmp.path(), source, &[("modules/web/worker.mjs", "")]);
    let result = crate::build(&crate::tests::options(&app, &tmp.path().join("out")));
    assert_ne!(result.exit_code, 0);
    let why = format!("{:?}", result.findings);
    assert!(why.contains("data/missing.bin"), "{why}");
}

#[test]
fn only_the_helper_receives_the_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let source = format!("{VIEWER}globalThis.note = \"__EXACT_APP_MODULES__\";\n");
    let files = [
        ("modules/web/worker.mjs", ""),
        ("modules/web/data/model.bin", ""),
    ];
    let app = viewer(tmp.path(), &source, &files);
    let out = tmp.path().join("out");
    crate::tests::publish(&app, &out);
    let (_, script) = provider(&out);
    assert!(script.contains("\"__EXACT_APP_MODULES__\""), "{script}");
    assert_eq!(script.matches("exact-app-modules/").count(), 1, "{script}");
    assert!(!script.contains("modules.mjs"), "{script}");
}

const LAZY_VIEWER: &str = r#"import { count } from "./count.mjs";
import { moduleURL } from "exact:modules";
export const late = () => import("./late.mjs");
export const format = () => import("./format.cjs");
export const files = () => import("exact:modules");
export const roster = {"viewer-view": {view: class {
  constructor({element}) { element.title = moduleURL("worker.mjs") + count.n; }
}}};
"#;

#[test]
fn a_lazy_import_stays_in_a_file_of_its_own() {
    let tmp = tempfile::tempdir().unwrap();
    let files = [
        ("modules/web/worker.mjs", ""),
        (
            "modules/viewer/web/count.mjs",
            "export const count = {n: 0};\n",
        ),
        (
            "modules/viewer/web/late.mjs",
            "import { count } from \"./count.mjs\";\nexport const late = () => \"late text\" + count.n;\n",
        ),
        (
            "modules/viewer/web/format.cjs",
            "exports.upper = text => text.toUpperCase();\n",
        ),
    ];
    let app = viewer(tmp.path(), LAZY_VIEWER, &files);
    let build = |name: &str| {
        let out = tmp.path().join(name);
        crate::tests::publish(&app, &out);
        let directory = crate::tests::addressed(&out, "exact-pkg/local/viewer/*/index.mjs");
        let directory = directory.unwrap().parent().unwrap().to_owned();
        let files: std::collections::BTreeMap<_, _> = fs::read_dir(&directory)
            .unwrap()
            .map(|file| file.unwrap().path())
            .map(|path| {
                let name = path.file_name().unwrap().to_str().unwrap().to_owned();
                (name, fs::read_to_string(path).unwrap())
            })
            .collect();
        let page = fs::read_to_string(out.join("index.html")).unwrap();
        (directory.file_name().unwrap().to_owned(), files, page)
    };
    let (directory, files, page) = build("first");
    // The bundler works in a new directory each time, which no file may name.
    let first = (directory, files, page);
    assert_eq!(first, build("again"));
    let (directory, files, page) = first;
    let holds = |text: &str| -> Vec<_> {
        let files = files.iter().filter(|(_, js)| js.contains(text));
        files.map(|(name, _)| name.as_str()).collect()
    };
    let [late] = holds("late text")[..] else {
        panic!("one lazy file");
    };
    assert_eq!(holds("../../../../exact-app-modules/").len(), 1);
    assert!(late != "index.mjs" && files.values().all(|js| !js.contains("import(\"")));

    // The page checks each file that opens the provider, and the loader each of the others.
    let integrity = |name: &str| {
        let digest = crate::chunk_api::inline_digest(files[name].as_bytes());
        format!("sha256-{digest}")
    };
    for name in files.keys() {
        let lazy = files["lazy.mjs"].contains(&integrity(name));
        assert_ne!(page.contains(&integrity(name)), lazy, "{name}");
    }
    assert!(!page.contains(&integrity(late)) && page.contains(&integrity("index.mjs")));

    let path = app.join("modules/viewer/web/late.mjs");
    let source = fs::read_to_string(&path).unwrap();
    fs::write(&path, source.replace("late text", "new text")).unwrap();
    assert_ne!(directory, build("second").0);
}

// The bundler calls a wrapper that it never writes for a file that imports itself.
#[test]
fn a_file_that_imports_itself_lazily_loads_its_own_output() {
    let tmp = tempfile::tempdir().unwrap();
    let own = r#"export const own = () => import("./index.mjs");
export const later = () => Promise.resolve().then(() => getSelection());
export const roster = {"viewer-view": {view: class {}}};
"#;
    let late = [(
        "modules/viewer/web/late.mjs",
        "export const again = () => import(\"./late.mjs\");\n",
    )];
    let lazy = format!("export const late = () => import(\"./late.mjs\");\n{own}");
    for (name, source, files) in [("alone", own, &[][..]), ("late", &lazy, &late)] {
        let app = viewer(&tmp.path().join(name), source, files);
        for development in [false, true] {
            let out = tmp.path().join(format!("{name}-{development}"));
            let options = crate::Build {
                development,
                ..crate::tests::options(&app, &out)
            };
            let result = crate::build(&options);
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
            let entry = crate::tests::addressed(&out, "exact-pkg/local/viewer/*/index.mjs");
            let entry = entry.unwrap();
            let texts: Vec<_> = fs::read_dir(entry.parent().unwrap())
                .unwrap()
                .map(|file| fs::read_to_string(file.unwrap().path()).unwrap())
                .collect();
            assert!(texts.iter().all(|text| !text.contains("require_")));
            assert!(
                texts.iter().any(|text| text.contains("getSelection()")),
                "{texts:?}"
            );
            let loads = |file: &str| {
                let call = format!("(\"{file}\")");
                texts.iter().filter(|text| text.contains(&call)).count()
            };
            assert_eq!(loads("index.mjs"), 1, "{texts:?}");
            // The entry and the file itself load the other file.
            assert_eq!(loads("chunk-1.mjs"), 2 * files.len(), "{texts:?}");
        }
    }
}

#[test]
fn a_release_minifies_each_file_of_a_provider() {
    let tmp = tempfile::tempdir().unwrap();
    let kept = "const spelledOut = value => {\n  return value + document.title;\n};\n";
    let late = format!(
        "{kept}if (process.env.NODE_ENV !== \"production\") console.log(\"library warning\");\n\
         export const late = () => spelledOut(spelledOut(\"late text\"));\n"
    );
    let source = format!("{kept}export const twice = () => spelledOut(spelledOut(1));\n");
    let files = [
        ("modules/web/worker.mjs", ""),
        (
            "modules/viewer/web/count.mjs",
            "export const count = {n: 0};\n",
        ),
        ("modules/viewer/web/late.mjs", &late),
        ("modules/viewer/web/format.cjs", "exports.upper = 1;\n"),
    ];
    for lazy in [false, true] {
        let mut source = source.clone();
        if lazy {
            source.push_str(LAZY_VIEWER);
        } else {
            source.push_str("export { late } from \"./late.mjs\";\nexport const roster = {\"viewer-view\": {view: class {}}};\n");
        }
        let app = viewer(&tmp.path().join(lazy.to_string()), &source, &files);
        let texts = |development| {
            let out = tmp.path().join(format!("{lazy}-{development}"));
            let options = crate::Build {
                development,
                ..crate::tests::options(&app, &out)
            };
            let result = crate::build(&options);
            assert_eq!(result.exit_code, 0, "{:?}", result.findings);
            let mut left = vec![out.join("exact-pkg/local/viewer")];
            let mut texts = Vec::new();
            while let Some(path) = left.pop() {
                if path.is_dir() {
                    left.extend(fs::read_dir(path).unwrap().map(|file| file.unwrap().path()));
                } else {
                    texts.push(fs::read_to_string(path).unwrap());
                }
            }
            texts
        };
        let readable = texts(true);
        assert!(readable.iter().any(|text| text.contains("spelledOut")));
        assert!(readable.iter().any(|text| text.contains("library warning")));
        let release = texts(false);
        assert_eq!(release.len(), readable.len());
        assert!(release.iter().any(|text| text.contains("late text")));
        for text in release {
            for left_out in ["spelledOut", "library warning", "\n  ", "// "] {
                assert!(!text.contains(left_out), "{left_out:?} in {text}");
            }
        }
    }
}

// The bundler writes a file for a lazy import in code that it drops.
#[test]
fn a_lazy_import_that_nothing_reaches_is_left_out() {
    let tmp = tempfile::tempdir().unwrap();
    let source = LAZY_VIEWER.replace("export const files", "const unused");
    let source = format!("import {{ used }} from \"./library.mjs\";\nused();\n{source}");
    let files = [
        ("modules/web/worker.mjs", ""),
        (
            "modules/viewer/web/count.mjs",
            "export const count = {n: 0};\n",
        ),
        ("modules/viewer/web/late.mjs", "export const late = 1;\n"),
        ("modules/viewer/web/format.cjs", "exports.upper = 1;\n"),
        (
            "modules/viewer/web/library.mjs",
            "export const used = () => {};\nexport const old = () => import(\"./dropped.mjs\");\n\
             export const older = () => import(\"./dropped.cjs\");\n",
        ),
        (
            "modules/viewer/web/dropped.mjs",
            "export const more = name => [import(name), import(\"./format.cjs\"), \"dropped text\"];\n",
        ),
        (
            "modules/viewer/web/dropped.cjs",
            "exports.text = \"dropped text\";\n",
        ),
    ];
    let app = viewer(tmp.path(), &source, &files);
    let out = tmp.path().join("out");
    crate::tests::publish(&app, &out);
    let entry = crate::tests::addressed(&out, "exact-pkg/local/viewer/*/index.mjs").unwrap();
    for file in fs::read_dir(entry.parent().unwrap()).unwrap() {
        let text = fs::read_to_string(file.unwrap().path()).unwrap();
        assert!(!text.contains("dropped text"), "{text}");
    }
}

#[test]
fn a_provider_that_imports_from_outside_the_bundle_is_refused() {
    for import in [
        "import(\"https://other.example/a.mjs\")",
        "import(document.title)",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let source = LAZY_VIEWER.replace("import(\"exact:modules\")", import);
        let files = [
            ("modules/web/worker.mjs", ""),
            (
                "modules/viewer/web/count.mjs",
                "export const count = {n: 0};\n",
            ),
            ("modules/viewer/web/late.mjs", ""),
            ("modules/viewer/web/format.cjs", ""),
        ];
        let app = viewer(tmp.path(), &source, &files);
        let result = crate::build(&crate::tests::options(&app, &tmp.path().join("out")));
        assert_ne!(result.exit_code, 0);
        let why = &result.findings[0].message;
        assert!(why.contains("use static paths"), "{why}");
    }
}

#[test]
fn a_provider_without_module_addresses_publishes_none_of_modules_web() {
    let tmp = tempfile::tempdir().unwrap();
    let source = "export const roster = {\"viewer-view\": {view: class {}}};\n";
    let app = viewer(tmp.path(), source, &[("modules/web/worker.mjs", "")]);
    let out = tmp.path().join("out");
    crate::tests::publish(&app, &out);
    assert!(!out.join("exact-app-modules").exists());
    let (_, script) = provider(&out);
    assert!(!script.contains("exact-app-modules") && !script.contains("moduleURL"));
}

#[test]
fn editing_the_app_module_keeps_the_client_shell_script() {
    const SOURCE: &str = r#"routes nav:
  home "/"
    item "/items/:id"
component App:
  resource title = loadTitle() as shape string
  view:
    column:
      text top(nav).url
      text title
"#;
    let (_temp, mut request) = crate::regressions_tests::fixture(SOURCE);
    request.development = false;
    let dir = request.app.join("modules/web");
    fs::create_dir_all(&dir).unwrap();
    // A request with constant arguments leaves in a script of its own.
    let feed = "source feed() -> Item:\n  url \"https://api.example/feed\"\n";
    let asks = SOURCE
        .replace(
            "component",
            &format!("type Item = {{ id: string }}\n{feed}component"),
        )
        .replace(
            "  view:",
            "  resource item = feed() as shape Item else empty()\n  view:",
        )
        + "      text item.id\n";
    // Threads project the documents of a site with many entries.
    for (source, entries) in [(SOURCE, 0), (SOURCE, 20), (asks.as_str(), 0)] {
        fs::write(request.app.join("app.contract"), source).unwrap();
        let urls: Vec<_> = (0..entries).map(|i| format!("/items/{i}")).collect();
        let manifest = serde_json::json!({
            "app": {"id": "dev.exact.test", "name": "Test"},
            "modules": ["app-sources"],
            "web_routes": {"client_shell": true},
            "web_entries": urls,
        });
        fs::write(request.app.join("app.json"), manifest.to_string()).unwrap();
        let versions = ["One", "Two"].map(|value| {
            let entry =
                format!("export function implementation(){{return {{loadTitle:()=>'{value}'}}}}");
            fs::write(dir.join("index.mjs"), entry).unwrap();
            let site = crate::prepare(&request).unwrap();
            let path = |prefix: &str| {
                let mut paths = site.files.keys().filter(|p| p.starts_with(prefix));
                let path = paths.next().unwrap().clone();
                assert!(paths.next().is_none());
                path
            };
            let script = path("assets/session.");
            let module = path("exact-app-modules/");
            let pages = site
                .files
                .iter()
                .filter(|(path, _)| path.ends_with(".html") && path.as_str() != "404.html");
            let mut count = 0;
            for (_, html) in pages {
                let html = std::str::from_utf8(html).unwrap();
                assert!(html.contains(&script));
                let early = html.contains("<script data-exact-route-requests>");
                assert_eq!(early, source != SOURCE);
                assert!(html.contains(&format!(r#" data-exact-module="/{module}""#)));
                count += 1;
            }
            assert_eq!(count, entries + 1);
            (script, module)
        });
        let [(before, old), (after, new)] = versions;
        assert_ne!(old, new);
        assert_eq!(before, after, "{entries} entries");
    }
}
