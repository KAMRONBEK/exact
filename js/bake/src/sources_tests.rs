use super::{sources, stage_capture, Scratch};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[test]
#[cfg(unix)]
fn source_capture_skips_nested_dot_directories_in_apps_and_mounts() {
    let parent = Scratch::new(&std::env::temp_dir()).unwrap();
    let app = parent.0.join("app");
    let shared = parent.0.join("shared");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"typescript":{"sources":{"shared":"../shared"}}}"#,
    )
    .unwrap();
    for root in [&app, &shared] {
        std::fs::create_dir_all(root.join("backend/priv")).unwrap();
        std::fs::write(root.join("backend/.settings.json"), "{}").unwrap();
    }
    let before = sources(&app).unwrap();
    assert!(before.contains_key(std::path::Path::new("backend/.settings.json")));
    assert!(before.contains_key(std::path::Path::new("shared/backend/.settings.json")));
    for root in [&app, &shared] {
        for cache in ["backend/.elixir_ls/build/lib/app", "server/.venv/bin"] {
            let dir = root.join(cache);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("cache.json"), "{}").unwrap();
            std::os::unix::fs::symlink(root.join("backend/priv"), dir.join("priv")).unwrap();
            std::os::unix::fs::symlink("missing-python", dir.join("python")).unwrap();
        }
    }
    assert_eq!(sources(&app).unwrap(), before);
    for link in ["backend/helper.ts", "backend/.linked"] {
        std::os::unix::fs::symlink(app.join("backend/priv"), app.join(link)).unwrap();
        assert!(sources(&app).unwrap_err().contains("source links"));
        std::fs::remove_file(app.join(link)).unwrap();
    }
}

#[test]
#[cfg(unix)]
fn source_capture_skips_module_xcframeworks_with_versioned_slices() {
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    std::fs::write(app.0.join("app.ts"), "export const grants = '';\n").unwrap();
    let before = sources(&app.0).unwrap();
    for modules in [
        "modules/apple",
        "ios/modules",
        "macos/modules",
        "tvos/modules",
    ] {
        let framework = app
            .0
            .join(modules)
            .join("Vendor.xcframework/macos-arm64/Vendor.framework");
        let version = framework.join("Versions/A");
        std::fs::create_dir_all(version.join("Resources")).unwrap();
        std::fs::write(version.join("Vendor"), b"binary").unwrap();
        std::fs::write(version.join("Resources/config.json"), b"{}").unwrap();
        std::os::unix::fs::symlink("A", framework.join("Versions/Current")).unwrap();
        for name in ["Vendor", "Resources"] {
            std::os::unix::fs::symlink(format!("Versions/Current/{name}"), framework.join(name))
                .unwrap();
        }
    }
    assert_eq!(sources(&app.0).unwrap(), before);
    let service = app.0.join("modules/apple/notification-service");
    std::fs::create_dir_all(&service).unwrap();
    std::os::unix::fs::symlink("../../../app.ts", service.join("helper.ts")).unwrap();
    assert!(sources(&app.0).unwrap_err().contains("source links"));
    std::fs::remove_file(service.join("helper.ts")).unwrap();
    // Skipping binary bundles must not admit source links beside them.
    std::os::unix::fs::symlink("../../app.ts", app.0.join("modules/apple/helper.ts")).unwrap();
    assert!(sources(&app.0).unwrap_err().contains("source links"));
}

#[test]
fn one_shot_reports_a_missing_peer_as_a_type_check_refusal() {
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    let stage = Scratch::new(&app.0).unwrap();
    let package = app.0.join("consumer");
    std::fs::create_dir_all(&package).unwrap();
    std::fs::create_dir_all(app.0.join("node_modules")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(&package, app.0.join("node_modules/consumer")).unwrap();
    #[cfg(windows)]
    std::os::windows::fs::symlink_dir(&package, app.0.join("node_modules/consumer")).unwrap();
    std::fs::write(package.join("package.json"), r#"{"name":"consumer","version":"1.0.0","types":"index.d.ts","peerDependencies":{"missing-peer":"^1.0.0"}}"#).unwrap();
    std::fs::write(
        package.join("index.d.ts"),
        "export type Value = import('missing-peer').Value;\n",
    )
    .unwrap();
    std::fs::write(
        stage.0.join("__exact_paths.json"),
        serde_json::json!({"app":app.0,"mounts":[]}).to_string(),
    )
    .unwrap();
    std::fs::write(stage.0.join("app.ts"), "import type { Value } from 'consumer'; export const appId = 'test.exact.peer'; export const grants = '';\n").unwrap();
    std::fs::write(stage.0.join("__exact_entry.ts"), "export * from './app';\n").unwrap();
    let error = super::compile_once(&stage.0, &super::Tools::default()).unwrap_err();
    assert_eq!(error, "the TypeScript does not compile (tsc):\nconsumer@1.0.0 requires peer missing-peer@^1.0.0, which is not installed in the app; install a compatible version");
}

#[test]
fn source_capture_names_a_file_above_the_per_file_limit() {
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    let path = app.0.join("oversized.json");
    let limit = 16 << 20;
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(limit).unwrap();
    assert_eq!(
        sources(&app.0).unwrap()[std::path::Path::new("oversized.json")].len(),
        limit as usize
    );
    file.set_len(limit + 1).unwrap();
    let error = sources(&app.0).unwrap_err();
    assert!(error.contains(&path.display().to_string()), "{error}");
    assert!(error.contains("16777217 bytes"), "{error}");
    assert!(error.contains("16 MiB per-file limit"), "{error}");
}

#[test]
fn source_capture_names_the_file_crossing_the_total_limit() {
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    for index in 0..4 {
        std::fs::File::create(app.0.join(format!("{index}.json")))
            .unwrap()
            .set_len(16 << 20)
            .unwrap();
    }
    assert_eq!(
        sources(&app.0)
            .unwrap()
            .values()
            .map(Vec::len)
            .sum::<usize>(),
        64 << 20
    );
    std::fs::write(app.0.join("extra.json"), b"x").unwrap();
    let error = sources(&app.0).unwrap_err();
    // Directory enumeration may reach the extra byte before any of the large files.
    assert!(
        (0..4)
            .map(|i| (format!("{i}.json"), 16 << 20))
            .chain([("extra.json".into(), 1)])
            .any(|(name, bytes)| error
                .contains(&format!("{} ({bytes} bytes)", app.0.join(name).display()))),
        "{error}"
    );
    assert!(error.contains("67108865 bytes"), "{error}");
    assert!(error.contains("64 MiB limit"), "{error}");
}

#[test]
fn source_capture_names_the_physical_file_in_an_oversized_mount() {
    let parent = Scratch::new(&std::env::temp_dir()).unwrap();
    let app = parent.0.join("app");
    let shared = parent.0.join("shared");
    std::fs::create_dir(&app).unwrap();
    std::fs::create_dir(&shared).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"typescript":{"sources":{"core":"../shared"}}}"#,
    )
    .unwrap();
    let path = shared.join("large.ts");
    std::fs::File::create(&path)
        .unwrap()
        .set_len((16 << 20) + 1)
        .unwrap();
    let error = sources(&app).unwrap_err();
    assert!(
        error.contains(&path.canonicalize().unwrap().display().to_string()),
        "{error}"
    );
    assert!(error.contains("16777217 bytes"), "{error}");
    assert!(error.contains("16 MiB per-file limit"), "{error}");
}

#[test]
fn mixed_bake_checks_rust_identity_without_executing_the_source() {
    use contract::DataSource;
    struct Rust;
    impl DataSource for Rust {
        fn app_id(&self) -> &str {
            "test.mixed"
        }
        fn query(
            &mut self,
            _: &str,
            _: &[exact_plan::Value],
        ) -> Result<exact_plan::Value, exact_runner::DataError> {
            panic!("metadata collection must not query the Rust source")
        }
        fn activate(&mut self) -> Result<(), exact_runner::DataError> {
            panic!("metadata collection must not activate the Rust source")
        }
    }
    let mixed = super::MixedSource {
        rust: &Rust,
        composer: None,
    };
    mixed.check_identity("test.mixed", None).unwrap();
    mixed
        .check_identity("test.mixed.dev", Some("test.mixed"))
        .unwrap();
    assert_eq!(
        mixed.check_identity("test.other.dev", Some("test.other")).unwrap_err(),
        "the Rust data's app_id is \"test.mixed\", but app.ts's is \"test.other.dev\" (a variant of \"test.other\"): the two halves of a mixed app declare one identity, so return either id or an empty one"
    );
    assert!(mixed.check_identity("test.mixed.dev", None).is_err());
}

#[test]
fn mixed_provider_types_follow_the_composer_and_survive_development_bakes() {
    use super::{bake_in, BakeMode, Composer, MixedSource, Producer, Seed, Tools};
    use exact_runner::{DataError, DataSource, Value};

    if !exact_js::ENGINE_LINKED {
        return;
    }
    struct Rust;
    impl DataSource for Rust {
        fn app_id(&self) -> &str {
            "test.mixed"
        }
        fn query(&mut self, _: &str, _: &[Value]) -> Result<Value, DataError> {
            Ok(Value::str("Rust"))
        }
    }
    struct Other;
    impl DataSource for Other {
        fn app_id(&self) -> &str {
            "test.other"
        }
        fn query(&mut self, source: &str, _: &[Value]) -> Result<Value, DataError> {
            Err(DataError::UnknownSource(source.into()))
        }
    }
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    let stage = Scratch::new(&std::env::temp_dir()).unwrap();
    std::fs::write(
        app.0.join("app.contract"),
        "component App\n  resource javascript = javascript() as shape string\n  resource rust = rust() as shape string\n  mutation written as shape string\n  action write\n    send written = rustWrite()\n  view\n    column\n      text javascript\n      text rust\n",
    )
    .unwrap();
    let source = "import type { TypeScriptSources, TypeScriptAnswer } from './app.contract.d.ts';\nexport const appId = 'test.mixed';\nexport const grants = '';\nconst sources: TypeScriptSources = { javascript: () => 'TypeScript' };\nexport const answer: TypeScriptAnswer = (source, args, store, storage, native) => sources[source](args, store, storage, native);\n";
    std::fs::write(app.0.join("app.ts"), source).unwrap();
    let composer = || Composer {
        rust_sources: vec!["rust".into(), "rustWrite".into()],
        compose: Box::new(|module| {
            Box::new(
                exact_data::Mixed::new(module, Rust, &["javascript"], &["rust", "rustWrite"])
                    .unwrap(),
            )
        }),
    };
    std::fs::write(app.0.join("app.contract.d.ts"), "stale declarations").unwrap();
    let tools = Tools::default();
    let baked = bake_in(
        &app.0,
        &tools,
        &stage.0,
        &mut Default::default(),
        BakeMode::Production(None),
        Some(MixedSource {
            rust: &Rust,
            composer: Some(composer()),
        }),
        None,
    )
    .unwrap();
    assert_eq!(
        std::fs::read_to_string(app.0.join("app.contract.d.ts")).unwrap(),
        baked.declarations,
        "a composer publishes its provider roster before type-checking, even with production trust"
    );
    // A Rust source naming another app is refused before the composer is given the pair.
    let other = bake_in(
        &app.0,
        &tools,
        &stage.0,
        &mut Default::default(),
        BakeMode::Production(None),
        Some(MixedSource {
            rust: &Other,
            composer: Some(Composer {
                rust_sources: vec!["rust".into(), "rustWrite".into()],
                compose: Box::new(|_| panic!("composed a pair the bake refuses")),
            }),
        }),
        None,
    );
    let error = other.err().expect("a Rust source naming another app");
    assert!(
        error.starts_with(
            "the Rust data's app_id is \"test.other\", but app.ts's is \"test.mixed\":"
        ),
        "{error}"
    );
    // An app.ts naming another app than app.json is refused as the plan's gate says it, before the Rust source is asked.
    std::fs::write(
        app.0.join("app.json"),
        r#"{"name":"Gate","app":{"id":"test.gate","name":"Gate"}}"#,
    )
    .unwrap();
    let gated = bake_in(
        &app.0,
        &tools,
        &stage.0,
        &mut Default::default(),
        BakeMode::Production(None),
        Some(MixedSource {
            rust: &Other,
            composer: Some(composer()),
        }),
        None,
    );
    std::fs::remove_file(app.0.join("app.json")).unwrap();
    let error = gated.err().expect("an app.ts naming another app");
    assert!(
        error.starts_with("AppMismatch { plan: \"test.gate\", host: \"test.mixed\""),
        "{error}"
    );
    let output = app.0.join("dist");
    baked.write_new(&output).unwrap();
    let mut seed = Seed::read(
        Some(&output.join("app.plan")),
        Some(&output.join("app.module.json")),
    )
    .unwrap()
    .unwrap();
    let mut producer = Producer::new(tools).unwrap();
    for _ in 0..2 {
        let development = producer.bake(&app.0, Some(&seed)).unwrap();
        assert_eq!(development.declarations, baked.declarations);
        assert_eq!(
            std::fs::read_to_string(app.0.join("app.contract.d.ts")).unwrap(),
            baked.declarations
        );
        let receipt: serde_json::Value = serde_json::from_str(&development.receipt).unwrap();
        assert_eq!(
            receipt["rustSources"],
            serde_json::json!(["rust", "rustWrite"])
        );
        seed = Seed::new(&development.plan, &["rust".into(), "rustWrite".into()]).unwrap();
    }
    std::fs::write(
        app.0.join("app.ts"),
        source.replace("{ javascript: () => 'TypeScript' }", "{}"),
    )
    .unwrap();
    let error = producer.bake(&app.0, Some(&seed)).err().unwrap();
    assert!(
        error.contains("javascript") && error.contains("TS2741"),
        "{error}"
    );

    std::fs::write(app.0.join("app.ts"), source).unwrap();
    let changed = Seed::new(&baked.plan, &["rust".into()]).unwrap();
    let error = producer.bake(&app.0, Some(&changed)).err().unwrap();
    assert!(
        error.contains("rustWrite") && error.contains("TS2741"),
        "{error}"
    );
}

#[test]
fn production_trust_with_a_composer_refreshes_editor_declarations() {
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "sources_tests::mixed_provider_types_follow_the_composer_and_survive_development_bakes",
        ])
        .env("EXACT_UPDATE_TRUST", "production")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn captures_fonts_and_complete_static_trees_without_following_links() {
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    let inputs = [
        ("app.ts", &b"export const appId = 'test.assets';"[..]),
        ("fonts/face.ttf", &b"font bytes"[..]),
        ("fonts/face.otf", &b"other font bytes"[..]),
        ("assets/icons/menu.svg", &b"<svg/>"[..]),
        ("assets/icons/raster/menu.png", &b"\x89PNG\x00\xff"[..]),
        ("assets/data.bin", &b"\x00\x01\xfe\xff"[..]),
        ("deck/index.html", &b"<!doctype html>"[..]),
        ("gpu/shaders/paint.wgsl", &b"@fragment fn paint() {}"[..]),
    ];
    for (name, bytes) in inputs {
        let path = app.0.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, bytes).unwrap();
    }
    std::fs::write(app.0.join("private.bin"), b"not an app asset").unwrap();
    // The driver's test file is no build's input (trivia F8).
    std::fs::write(app.0.join("app.test.contract"), b"test \"t\"\n").unwrap();
    // Nor is the app's `.exact/`: an agent's evidence and runtime files (Depot).
    std::fs::create_dir_all(app.0.join(".exact/evidence")).unwrap();
    std::fs::write(app.0.join(".exact/evidence/results.json"), b"{}").unwrap();
    // Nor a web build in `dist` and what it keeps beside it (`web-build --out dist`), each a tree of
    // what the capture would otherwise take; a source whose name only starts so is still one.
    for name in [
        "dist",
        "dist.gen/0123",
        "dist.leases/0123",
        "dist.previous",
        "dist.stage-a1b2c3",
    ] {
        std::fs::create_dir_all(app.0.join(name)).unwrap();
        std::fs::write(app.0.join(name).join("app.js"), b"built").unwrap();
    }
    for name in ["dist.gen.reaped", "dist.lock"] {
        std::fs::write(app.0.join(name), b"0").unwrap();
    }
    assert!(super::beside::beside_dist("dist.gen") && !super::beside::beside_dist("dist.stage-"));
    assert!(!super::beside::beside_dist("dist.config.ts"));
    let captured = sources(&app.0).unwrap();
    assert_eq!(captured.len(), inputs.len());
    for (name, bytes) in inputs {
        assert_eq!(captured[std::path::Path::new(name)], bytes);
    }
    std::fs::write(app.0.join("assets/icons/menu.svg"), b"<svg>changed</svg>").unwrap();
    assert_ne!(sources(&app.0).unwrap(), captured);
    std::fs::remove_file(app.0.join("assets/data.bin")).unwrap();
    assert!(!sources(&app.0)
        .unwrap()
        .contains_key(std::path::Path::new("assets/data.bin")));
    #[cfg(unix)]
    {
        // A link the capture never reads is no input (CLAUDE.md beside an
        // app's AGENTS.md); one it would read, or a directory, is refused.
        std::fs::write(app.0.join("AGENTS.md"), b"notes").unwrap();
        std::os::unix::fs::symlink("AGENTS.md", app.0.join("CLAUDE.md")).unwrap();
        let unchanged = sources(&app.0).unwrap();
        assert!(!unchanged.contains_key(std::path::Path::new("CLAUDE.md")));
        // Anything else is refused: a directory, a script no capture lists
        // (the web bundler would follow it), a document inside an asset tree.
        for (target, link) in [
            ("fonts", "more"),
            ("private.bin", "helper.js"),
            ("AGENTS.md", "assets/notes.md"),
        ] {
            std::os::unix::fs::symlink(app.0.join(target), app.0.join(link)).unwrap();
            assert!(
                sources(&app.0).unwrap_err().contains("source links"),
                "{link}"
            );
            std::fs::remove_file(app.0.join(link)).unwrap();
        }
        std::os::unix::fs::symlink(app.0.join("private.bin"), app.0.join("assets/link.bin"))
            .unwrap();
        assert!(sources(&app.0).unwrap_err().contains("source links"));
    }
}

#[test]
fn a_mounted_directory_is_captured_beside_app_ts_and_nothing_else_of_it() {
    let parent = Scratch::new(&std::env::temp_dir()).unwrap();
    let app = parent.0.join("app");
    let core = parent.0.join("shared/core");
    std::fs::create_dir_all(&app).unwrap();
    std::fs::create_dir_all(core.join("deep")).unwrap();
    std::fs::write(app.join("app.ts"), "import { x } from './core/model';").unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"typescript":{"sources":{"core":"../shared/core"}}}"#,
    )
    .unwrap();
    std::fs::write(core.join("model.ts"), "export const x = 1;").unwrap();
    std::fs::write(core.join("deep/rules.json"), "{}").unwrap();
    std::fs::write(core.join("notes.md"), "not TypeScript").unwrap();
    let captured = sources(&app).unwrap();
    let names: Vec<_> = captured.keys().map(|p| p.as_path()).collect();
    assert_eq!(
        names,
        [
            "app.json",
            "app.ts",
            "core/deep/rules.json",
            "core/model.ts"
        ]
        .map(std::path::Path::new)
    );
    // Where each came from, for Cargo's rerun lines.
    let root = app.canonicalize().unwrap();
    let mounted = super::mounts(&root).unwrap();
    assert_eq!(
        super::origin(&root, &mounted, std::path::Path::new("core/model.ts")),
        core.canonicalize().unwrap().join("model.ts")
    );
    // An editor's link of that name is skipped; a real directory is refused.
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&core, app.join("core")).unwrap();
        assert_eq!(sources(&app).unwrap(), captured);
        std::fs::remove_file(app.join("core")).unwrap();
    }
    std::fs::create_dir(app.join("core")).unwrap();
    assert!(sources(&app)
        .unwrap_err()
        .contains("mounted from typescript.sources"));
    std::fs::remove_dir(app.join("core")).unwrap();
    // A mount must be outside the app, and not a reserved name.
    for bad in [
        r#"{"typescript":{"sources":{"core":"."}}}"#,
        r#"{"typescript":{"sources":{"assets":"../shared/core"}}}"#,
        r#"{"typescript":{"sources":{"core":"/etc"}}}"#,
        r#"{"typescript":{"sources":{"core":"../missing"}}}"#,
        r#"{"typescript":{"sources":{"core":"../shared/core","shared":"../shared"}}}"#,
    ] {
        std::fs::write(app.join("app.json"), bad).unwrap();
        assert!(
            sources(&app).unwrap_err().contains("typescript.sources"),
            "{bad}"
        );
    }
    // A missing one says where it was resolved from.
    std::fs::write(
        app.join("app.json"),
        r#"{"typescript":{"sources":{"core":"../missing"}}}"#,
    )
    .unwrap();
    assert!(sources(&app)
        .unwrap_err()
        .contains("../missing, resolved from the app's directory"));
}

#[test]
fn tsconfig_paths_reach_the_type_checker_and_bundler_without_hermes() {
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    std::fs::create_dir_all(app.0.join("lib")).unwrap();
    std::fs::write(app.0.join("lib/word.ts"), "export const word = 'mapped';").unwrap();
    std::fs::write(
        app.0.join("__exact_entry.ts"),
        "export { word } from '@/word';",
    )
    .unwrap();
    std::fs::write(
        app.0.join("tsconfig.json"),
        r#"{
        // The first candidate is absent; TypeScript tries the next one.
        "compilerOptions": {"baseUrl":"lib", "paths":{"@/*":["absent/*", "*"]}},
    }"#,
    )
    .unwrap();
    super::compile_once(&app.0, &super::Tools::default()).unwrap();
    assert!(std::fs::read_to_string(app.0.join("app.js"))
        .unwrap()
        .contains("mapped"));
}

#[test]
fn captured_module_guard_uses_real_files_and_path_components() {
    let parent = Scratch::new(&std::env::temp_dir()).unwrap();
    let stage = parent.0.join("captured café space");
    let sibling = parent.0.join("captured café space-other");
    std::fs::create_dir_all(stage.join("nested")).unwrap();
    std::fs::create_dir_all(&sibling).unwrap();
    std::fs::write(stage.join("nested/file.ts"), "export const n = 1;").unwrap();
    std::fs::write(sibling.join("outside.ts"), "export const n = 2;").unwrap();
    super::resident::write_config(&stage).unwrap();
    let checked = exact_bake::bun()
        .args([
            "--input-type=module",
            "-e",
            r#"
import assert from 'node:assert/strict';
import { realpathSync, symlinkSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
const stage=process.argv[1], sibling=stage+'-other';
const { assertCapturedModule: check } = await import(pathToFileURL(resolve(stage,'__exact_config.mjs')).href);
const file=resolve(stage,'nested/file.ts');
check(stage,file);
check(realpathSync(stage),file);
check(stage,realpathSync(file));
if(process.platform==='win32') {
  check(stage,file.replaceAll('\\','/'));
  check(stage,file.toUpperCase());
  // Synthetic canonical names model a case-sensitive parent's two siblings.
  // This exercises the exact reconstruction guard, not NTFS case mode.
  const native=realpathSync.native;
  try {
    realpathSync.native=path=>path===file ? native(file).replace('captured café space','CAPTURED café space') : native(path);
    assert.throws(()=>check(stage,file),/module outside captured app/);
  } finally { realpathSync.native=native; }
}
for(const bad of [
  'nested/file.ts', '\0virtual', resolve(stage,'missing.ts'), stage,
  resolve(stage,'nested'), resolve(sibling,'outside.ts'),
  resolve(stage,'..',sibling.split(/[\\/]/).at(-1),'outside.ts'),
]) assert.throws(()=>check(stage,bad),String(bad));
const link=resolve(stage,'escape');
let linked=true;
try { symlinkSync(sibling,link,process.platform==='win32' ? 'junction' : 'dir'); }
catch(error) {
  if(!['EPERM','EACCES'].includes(error.code))throw error;
  linked=false;
  console.error('outside-link fixture unavailable: '+error.code);
}
if(linked) {
  assert.throws(()=>check(stage,resolve(link,'outside.ts')),/module outside captured app/);
  console.log('captured module guard: real nested file accepted; outside link refused');
}
"#,
        ])
        .arg(&stage)
        .output()
        .unwrap();
    assert!(
        checked.status.success(),
        "{}",
        String::from_utf8_lossy(&checked.stderr)
    );
    println!(
        "{}{}",
        String::from_utf8_lossy(&checked.stdout),
        String::from_utf8_lossy(&checked.stderr)
    );
}

#[test]
fn native_resource_trees_are_not_captured_as_typescript_or_assets() {
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    std::fs::create_dir_all(app.0.join("server/@scope")).unwrap();
    std::fs::write(
        app.0.join("app.json"),
        r#"{"host":{"macos":{"resources":[{"from":"server","to":"Resources/server"}]}}}"#,
    )
    .unwrap();
    std::fs::write(app.0.join("server/@scope/large.json"), vec![b' '; 65 << 20]).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("large.json", app.0.join("server/@scope/link")).unwrap();
    let captured = sources(&app.0).unwrap();
    assert_eq!(captured.len(), 1);
    assert!(captured.contains_key(std::path::Path::new("app.json")));
}

#[test]
fn sources_capture_reads_manifest_with_literal_raw_value_composite_key_id() {
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    let composite = format!("MLDSA65-Ed25519-SHA512:{}", "A".repeat(2644));
    std::fs::write(
        app.0.join("app.json"),
        serde_json::json!({
            "name": "RawKey",
            "app": { "id": "test.rawkey", "name": "RawKey" },
            "deploy": {
                "store": { "linux": "A" },
                "signing": { "keys": { "$serde_json::private::RawValue": composite } }
            }
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(app.0.join("app.ts"), "export const x = 1;\n").unwrap();
    let captured = sources(&app.0).unwrap();
    assert!(captured.contains_key(std::path::Path::new("app.json")));
    assert!(captured.contains_key(std::path::Path::new("app.ts")));
}

/// A tree only iOS declares (`host.ios.resources`) is not captured either:
/// a file in it over the capture's per-file cap does not fail the bake.
#[test]
fn an_ios_resource_tree_is_not_captured_as_typescript() {
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    std::fs::create_dir_all(app.0.join("shipped")).unwrap();
    std::fs::write(
        app.0.join("app.json"),
        r#"{"host":{"ios":{"resources":[{"from":"shipped","to":"Resources/shipped"}]}}}"#,
    )
    .unwrap();
    std::fs::write(app.0.join("shipped/catalog.json"), vec![b' '; 17 << 20]).unwrap();
    let captured = sources(&app.0).unwrap();
    assert_eq!(
        captured.len(),
        1,
        "{:?}",
        captured.keys().collect::<Vec<_>>()
    );
}

/// A declared tree is known by identity, not by spelling: where the volume
/// resolves a `from` in another case or Unicode normalization to the
/// directory (macOS's, by default), the tree is excluded; a sibling directory
/// is never taken for it.
#[test]
fn a_resource_tree_is_excluded_by_identity_not_spelling() {
    let nfd = "cafe\u{301}";
    for (on_disk, declared) in [("Shipped", "shipped"), (nfd, "caf\u{e9}")] {
        let app = Scratch::new(&std::env::temp_dir()).unwrap();
        std::fs::create_dir_all(app.0.join(on_disk)).unwrap();
        std::fs::create_dir_all(app.0.join("sibling")).unwrap();
        std::fs::write(app.0.join("sibling/kept.json"), b"{}").unwrap();
        std::fs::write(
            app.0.join("app.json"),
            format!(r#"{{"host":{{"ios":{{"resources":[{{"from":"{declared}","to":"Resources/shipped"}}]}}}}}}"#),
        )
        .unwrap();
        std::fs::write(
            app.0.join(on_disk).join("catalog.json"),
            vec![b' '; 17 << 20],
        )
        .unwrap();
        if !app.0.join(declared).exists() {
            continue; // This volume does not resolve the declared name to the directory.
        }
        let captured = sources(&app.0).unwrap();
        let names: Vec<_> = captured.keys().collect();
        assert_eq!(
            names.len(),
            2,
            "{on_disk:?} declared {declared:?}: {names:?}"
        );
        assert!(captured.contains_key(std::path::Path::new("sibling/kept.json")));
    }
}

/// A Cargo bake reruns on each package's installed paths and on each
/// captured file where it was read: a package reached through a file link
/// has no installed path, and its files are still watched.
#[test]
fn cargo_watches_captured_package_files_and_installed_paths() {
    let stage = Scratch::new(&std::env::temp_dir()).unwrap();
    std::fs::write(
        stage.0.join("__exact_packages.json"),
        r#"{"packages":[["a@1.0.0","/real/a",["/app/node_modules/a"]],["b@1.0.0","/real/b",[]]],"files":[["b@1.0.0","extra.js","/real/b/extra.js","x"]],"edges":[],"digests":{"a@1.0.0":"d"}}"#,
    )
    .unwrap();
    let code = super::package_code(&stage.0).unwrap();
    for path in ["/app/node_modules/a", "/real/b/extra.js"] {
        assert!(
            code.watched.contains(&std::path::PathBuf::from(path)),
            "{path}"
        );
    }
    assert_eq!(code.packages["a@1.0.0"], "d");
}

/// A bake made outside Cargo gives the archive only what Rust compiles: its
/// entry reads the plan the link carries, and a plan an earlier bake in
/// Cargo left is gone; a file whose bytes did not change keeps its time.
#[test]
fn a_linked_bake_gives_the_archive_what_rust_compiles() {
    let baked = Scratch::new(&std::env::temp_dir()).unwrap();
    let out = Scratch::new(&std::env::temp_dir()).unwrap();
    for name in super::COMPILED {
        std::fs::write(baked.0.join(name), name).unwrap();
    }
    std::fs::write(baked.0.join("app.plan"), "plan").unwrap();
    std::fs::write(out.0.join("app.plan"), "stale").unwrap();
    std::fs::write(out.0.join("module.rs"), "module.rs").unwrap();
    let kept = std::fs::metadata(out.0.join("module.rs"))
        .unwrap()
        .modified()
        .unwrap();
    super::take_baked(&baked.0, &out.0).unwrap();
    for name in super::COMPILED {
        assert_eq!(std::fs::read_to_string(out.0.join(name)).unwrap(), name);
    }
    let modified = std::fs::metadata(out.0.join("module.rs"))
        .unwrap()
        .modified()
        .unwrap();
    assert_eq!(modified, kept);
    assert_eq!(
        std::fs::read_to_string(out.0.join("baked.rs")).unwrap(),
        super::LINKED
    );
    assert!(!out.0.join("app.plan").exists());
}

#[test]
fn apple_cargo_bake_reports_each_warning_site_to_drives() {
    if !exact_js::ENGINE_LINKED {
        return;
    }
    const APP: &str = "EXACT_TEST_CARGO_WARNING_APP";
    if let Some(app) = std::env::var_os(APP) {
        super::build(std::path::Path::new(&app), "macos").unwrap();
        return;
    }
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    let out = Scratch::new(&std::env::temp_dir()).unwrap();
    std::fs::write(
        app.0.join("app.json"),
        r#"{"app":{"id":"test.warnings","name":"Warnings"},"host":{"web":{}}}"#,
    )
    .unwrap();
    std::fs::write(app.0.join("app.ts"), "export const appId = 'test.warnings';\nexport const grants = '';\nexport const answer = () => { throw new Error('no sources'); };\n").unwrap();
    std::fs::write(app.0.join("app.contract"), "component App\n  view\n    main\n      image \"symbol:sf/flag.one\"\n      image \"symbol:sf/flag.two\"\n").unwrap();

    let mut run = std::process::Command::new(std::env::current_exe().unwrap());
    run.args([
        "--exact",
        "sources_tests::apple_cargo_bake_reports_each_warning_site_to_drives",
        "--nocapture",
    ])
    .env(APP, &app.0)
    .env("OUT_DIR", &out.0)
    .env("TARGET", "aarch64-apple-darwin")
    .env_remove("EXACT_UPDATE_TRUST")
    .env_remove("EXACT_BAKED")
    .env_remove("EXACT_RUST_BAKE")
    .env_remove("EXACT_WARNINGS_WHOLE");
    for whole in [false, true] {
        if whole {
            run.env("EXACT_WARNINGS_WHOLE", "1");
        }
        let result = run.output().unwrap();
        let stdout = String::from_utf8(result.stdout).unwrap();
        assert!(
            result.status.success(),
            "{stdout}\n{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let symbols: Vec<_> = stdout
            .lines()
            .filter_map(|line| line.strip_prefix("cargo:warning="))
            .filter(|line| line.contains("[lower-symbol-platform]"))
            .collect();
        if whole {
            assert_eq!(symbols.len(), 2, "{symbols:?}");
            assert!(symbols[0].contains("app.contract:4:"), "{}", symbols[0]);
            assert!(symbols[1].contains("app.contract:5:"), "{}", symbols[1]);
            assert!(stdout.contains("cargo:rerun-if-env-changed=EXACT_WARNINGS_WHOLE"));
        } else {
            assert_eq!(symbols.len(), 1, "{symbols:?}");
            assert!(symbols[0].contains("2 SF Symbol uses"), "{}", symbols[0]);
        }
    }
}

/// A linked bake's `module.rs` names neither the bytecode's bytes nor their
/// hash, so an edit to the TypeScript alone compiles no Rust; the embedded
/// one includes the bytecode and says its hash.
#[test]
fn a_linked_module_leaves_its_bytecode_to_the_link() {
    let meta = serde_json::json!({"appId": "a", "grants": "", "module": {"sha256": "beef"}});
    let linked = super::module_constants(
        &meta,
        false,
        "ios",
        true,
        None,
        None,
        &serde_json::Value::Null,
    )
    .unwrap();
    assert!(
        !linked.contains("beef") && !linked.contains("app.hbc"),
        "{linked}"
    );
    assert!(
        linked.contains("::exact_apple::baked::bytecode()"),
        "{linked}"
    );
    let embedded = super::module_constants(
        &meta,
        false,
        "ios",
        false,
        None,
        None,
        &serde_json::Value::Null,
    )
    .unwrap();
    assert!(
        embedded.contains("REVISION: &str = \"beef\"") && embedded.contains("/app.hbc"),
        "{embedded}"
    );
}

#[test]
fn android_image_grants_do_not_change_generated_rust() {
    let meta =
        |grants| serde_json::json!({"appId": "a", "module": {"sha256": "beef"}, "grants": grants});
    let generate = |grants, android_payload| {
        super::module_constants(
            &meta(grants),
            false,
            "linux",
            false,
            android_payload,
            None,
            &serde_json::Value::Null,
        )
        .unwrap()
    };
    let before = "net.fetch https://one.example";
    let after = "net.fetch https://two.example";
    let development = Some(super::AndroidImage::Development);
    assert_eq!(generate(before, development), generate(after, development));
    assert_ne!(generate(before, None), generate(after, None));
}

#[test]
fn android_image_surface_roster_does_not_change_generated_rust() {
    let generate = |arity, android| {
        let meta = serde_json::json!({"surfaces": {"spark": arity}});
        super::linked::canvas_surfaces(&meta, false, android)
    };
    assert_eq!(generate(1, true), generate(2, true));
    assert!(generate(2, true).contains("baked_canvas_surfaces"));
    assert_ne!(generate(1, false), generate(2, false));
}

#[test]
fn android_image_module_uses_symbols_accepted_by_rust_2018() {
    let generate = |app, image| {
        let meta = serde_json::json!({
            "appId": app, "grants": "", "module": {"sha256": "beef"}, "surfaces": {"spark": 1},
        });
        let mut module = super::module_constants(
            &meta,
            false,
            "android",
            false,
            Some(image),
            None,
            &serde_json::Value::Null,
        )
        .unwrap();
        module.push_str(&super::linked::canvas_surfaces(&meta, false, true));
        module
    };
    let production = super::AndroidImage::Production;
    let development = super::AndroidImage::Development;
    let module = generate("a", development);
    assert_eq!(
        module.matches(r#"android_baked!("exact_app_hbc")"#).count(),
        1
    );
    assert_eq!(
        module
            .matches(r#"android_baked!("exact_app_module_json")"#)
            .count(),
        2
    );
    assert!(module.contains(r#"APP: &str = "a""#));
    let released = generate("a", production);
    assert_eq!(released, generate("b", production));
    assert!(released.contains("::exact_painted::android::baked_app("));
    assert!(!released.contains(r#"APP: &str = "a""#));
}

/// A linked bake's entry names an unnamed source by the id the link carries,
/// never by a literal, so two apps that differ only in identity compile the
/// same entry; an embedded bake names it by the manifest's id.
#[test]
fn a_linked_entry_names_its_source_from_the_link() {
    use crate::linked::{embedded_entry, EntryIdentity};
    let inputs = |app: &str| serde_json::json!({"app": app, "linked": []});
    for mode in ["off", "native", "tiered", "wasm"] {
        let apple = embedded_entry(
            mode,
            &inputs("com.example.a"),
            EntryIdentity::AppleLink,
            false,
        )
        .unwrap();
        assert!(
            apple.contains(&format!(".named({})", crate::linked::LINKED_APP)),
            "{apple}"
        );
        for unreached in [true, false] {
            let android = |app| {
                embedded_entry(mode, &inputs(app), EntryIdentity::AndroidImage, unreached).unwrap()
            };
            let entry = android("com.example.a");
            assert_eq!(entry, android("com.example.b"));
            assert!(
                entry.contains(".named(::exact_painted::android::baked_app("),
                "{entry}"
            );
            if unreached {
                assert!(
                    entry.contains("grants: ::exact_painted::android::baked_grants("),
                    "{entry}"
                );
            }
        }
        let embedded = embedded_entry(
            mode,
            &inputs("com.example.a"),
            EntryIdentity::Embedded,
            false,
        )
        .unwrap();
        assert!(embedded.contains(".named(\"com.example.a\")"), "{embedded}");
    }
}

/// LLP 1154 D3: the one direct dependency whose `exact.json`, at its root,
/// declares `native` fills the slot, whatever its `exports` "." names (here
/// its TypeScript driver). On a native platform `module.rs` joins its shim
/// by an absolute `#[path]` and writes the factory; the web gets neither; a
/// second such dependency refuses the bake, naming both. Every package file
/// the choice read is watched, and one it cannot read refuses the bake.
#[test]
fn a_package_declaring_native_writes_the_factory_and_a_second_refuses() {
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    let package = |name: &str, declaration: &str| {
        let dir = app.0.join("node_modules").join(name);
        std::fs::create_dir_all(dir.join("native")).unwrap();
        std::fs::write(
            dir.join("package.json"),
            r#"{"exports": {".": "./driver.js"}}"#,
        )
        .unwrap();
        std::fs::write(dir.join("exact.json"), declaration).unwrap();
        std::fs::write(dir.join("native/lib.rs"), "").unwrap();
        dir
    };
    let vault = package(
        "@fixture/vault",
        r#"{"native": {"rust": "native/lib.rs", "class": "Vault", "library": {}}, "web": {"assets": []}}"#,
    );
    package("@fixture/plain", r#"{"kind": "interface", "names": []}"#);
    let manifest = |deps: &str| {
        std::fs::write(
            app.0.join("package.json"),
            format!(r#"{{"dependencies": {{{deps}}}}}"#),
        )
        .unwrap()
    };
    manifest(r#""@fixture/vault": "1.0.0", "@fixture/plain": "1.0.0""#);
    let selection = contract::native::native_slot(&app.0).unwrap();
    // Every declaration read is watched, the one without `native` too: adding
    // it there asks for the choice again, and so for `bake-native-twice`.
    let plain = app.0.join("node_modules/@fixture/plain");
    for file in [
        app.0.join("package.json"),
        plain.join("package.json"),
        plain.join("exact.json"),
        vault.join("exact.json"),
    ] {
        let file = std::fs::canonicalize(file).unwrap();
        assert!(
            selection.watched.contains(&file),
            "{} is not watched: {:?}",
            file.display(),
            selection.watched
        );
    }
    let slot = selection.slot.unwrap();
    assert_eq!(
        (slot.package.as_str(), slot.class.as_str()),
        ("@fixture/vault", "Vault")
    );
    let root = std::fs::canonicalize(vault.join("native/lib.rs")).unwrap();
    assert_eq!(slot.root, root);
    // The link reads the rest of `native` from the same declaration.
    assert!(slot.native["library"].is_object(), "{:?}", slot.native);
    let meta = serde_json::json!({"appId": "a", "grants": "", "module": {"sha256": "beef"}});
    let linux = super::module_constants(
        &meta,
        false,
        "linux",
        false,
        None,
        Some(&slot),
        &serde_json::Value::Null,
    )
    .unwrap();
    assert!(
        linux.contains(&format!("#[path = {:?}]\n", root.display().to_string()))
            && linux.contains("mod exact_native_shim;")
            && linux.contains("pub fn exact_native(_grants: &str) -> Box<dyn exact_js::NativeModule> {\n    Box::new(exact_native_shim::Vault::new(&APP))\n}"),
        "{linux}"
    );
    let web = super::module_constants(
        &meta,
        false,
        "web",
        false,
        None,
        Some(&slot),
        &serde_json::Value::Null,
    )
    .unwrap();
    assert!(!web.contains("exact_native"), "{web}");

    package(
        "second",
        r#"{"native": {"rust": "native/lib.rs", "class": "Second"}}"#,
    );
    manifest(r#""@fixture/vault": "1.0.0", "second": "1.0.0""#);
    let refused = contract::native::native_slot(&app.0).unwrap_err();
    assert!(
        refused.starts_with("bake-native-twice: @fixture/vault and second each declare"),
        "{refused}"
    );

    // What the choice cannot read it refuses, as it cannot watch a missing file.
    manifest(r#""@fixture/vault": "1.0.0", "absent": "1.0.0""#);
    let refused = contract::native::native_slot(&app.0).unwrap_err();
    assert!(
        refused.starts_with("bake-native-missing: the app depends on absent, which is not installed: run bun install"),
        "{refused}"
    );
    // A dependency with no exact.json declares nothing. The file is watched
    // for its appearance, not the package's directory, which Cargo scans
    // recursively, so a write anywhere in the package (its own build output)
    // would rerun the bake.
    let bare = package("bare", "{}");
    std::fs::remove_file(bare.join("exact.json")).unwrap();
    manifest(r#""@fixture/vault": "1.0.0", "bare": "1.0.0""#);
    let selection = contract::native::native_slot(&app.0).unwrap();
    assert_eq!(selection.slot.unwrap().package, "@fixture/vault");
    let bare = std::fs::canonicalize(&bare).unwrap();
    assert!(
        !selection.watched.contains(&bare),
        "{:?}",
        selection.watched
    );
    assert!(
        selection.watched.contains(&bare.join("package.json")),
        "{:?}",
        selection.watched
    );
    assert_eq!(selection.optional, vec![bare.join("exact.json")]);
    // One whose package.json exports an exact.json that is not there is refused.
    let exporting = package("exporting", "{}");
    std::fs::write(
        exporting.join("package.json"),
        r#"{"exports": {".": "./exact.json"}}"#,
    )
    .unwrap();
    std::fs::remove_file(exporting.join("exact.json")).unwrap();
    manifest(r#""@fixture/vault": "1.0.0", "exporting": "1.0.0""#);
    let refused = contract::native::native_slot(&app.0).unwrap_err();
    assert!(
        refused.starts_with("bake-native-declaration: exporting's package.json exports ")
            && refused.ends_with("exact.json, which does not exist"),
        "{refused}"
    );
    package("unread", r#"{"native": "#);
    manifest(r#""@fixture/vault": "1.0.0", "unread": "1.0.0""#);
    let refused = contract::native::native_slot(&app.0).unwrap_err();
    assert!(
        refused.starts_with("bake-native-declaration: unread's exact.json (")
            && refused.contains("is not JSON: "),
        "{refused}"
    );
}

// A bake that removed a staged file and then failed a later write leaves
// the stage short of what the capture held: the next bake neither stumbles
// on the file already gone nor trusts a restored one to be on disk.
#[test]
fn a_stage_left_by_a_failed_write_is_finished_by_the_next_bake() {
    let stage = Scratch::new(&std::env::temp_dir()).unwrap();
    let capture = |files: &[(&str, &str)]| -> BTreeMap<PathBuf, Vec<u8>> {
        files
            .iter()
            .map(|(name, text)| (PathBuf::from(name), text.as_bytes().to_vec()))
            .collect()
    };
    let mut previous = BTreeMap::new();
    stage_capture(&stage.0, &mut previous, &capture(&[("app.ts", "one")])).unwrap();
    // A directory where the next file goes fails its write.
    std::fs::create_dir_all(stage.0.join("blocked.ts")).unwrap();
    assert!(stage_capture(&stage.0, &mut previous, &capture(&[("blocked.ts", "x")])).is_err());
    assert!(!stage.0.join("app.ts").exists());
    stage_capture(&stage.0, &mut previous, &capture(&[("app.ts", "one")])).unwrap();
    assert_eq!(std::fs::read(stage.0.join("app.ts")).unwrap(), b"one");
    assert_eq!(previous, capture(&[("app.ts", "one")]));
    std::fs::remove_file(stage.0.join("app.ts")).unwrap();
    stage_capture(&stage.0, &mut previous, &BTreeMap::new()).unwrap();
    assert!(previous.is_empty());
}

#[test]
fn development_trust_refreshes_editor_declarations_in_a_one_shot_bake() {
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    let stage = Scratch::new(&std::env::temp_dir()).unwrap();
    let beside = app.0.join(super::DECLARATIONS);
    let earlier = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1);
    for (resident, trust, refresh) in [
        (false, None, true),
        (false, Some("production"), false),
        (false, Some("development"), true),
        (true, None, true),
    ] {
        std::fs::write(&beside, "old source signature").unwrap();
        super::write_declarations(&app.0, &stage.0, "fresh source signature", resident, trust)
            .unwrap();
        assert_eq!(
            std::fs::read_to_string(stage.0.join(super::DECLARATIONS)).unwrap(),
            "fresh source signature"
        );
        assert_eq!(
            std::fs::read_to_string(&beside).unwrap(),
            if refresh && std::env::var("EXACT_WEB_TYPES").as_deref() != Ok("private") {
                "fresh source signature"
            } else {
                "old source signature"
            }
        );
        let file = std::fs::OpenOptions::new()
            .write(true)
            .open(&beside)
            .unwrap();
        file.set_modified(earlier).unwrap();
        super::write_declarations(&app.0, &stage.0, "fresh source signature", resident, trust)
            .unwrap();
        assert_eq!(
            std::fs::metadata(&beside).unwrap().modified().unwrap(),
            earlier,
            "unchanged declarations must not trigger an editor watcher"
        );
    }
}

#[test]
fn private_checks_keep_editor_declarations() {
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "sources_tests::development_trust_refreshes_editor_declarations_in_a_one_shot_bake",
        ])
        .env("EXACT_WEB_TYPES", "private")
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
}

#[test]
fn embedded_rust_zero_sources_admits_signed_typescript_ota_automatically() {
    if !exact_js::ENGINE_LINKED {
        return;
    }
    if std::env::var_os("EXACT_TEST_EMBEDDED_RUST_OTA").is_none() {
        let out = Scratch::new(&std::env::temp_dir()).unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "sources_tests::embedded_rust_zero_sources_admits_signed_typescript_ota_automatically",
            ])
            .env("EXACT_TEST_EMBEDDED_RUST_OTA", "1")
            .env("OUT_DIR", &out.0)
            .env("TARGET", "x86_64-unknown-linux-gnu")
            .env_remove("EXACT_UPDATE_TRUST")
            .env_remove("EXACT_UPDATE_RECEIPT")
            .env_remove("EXACT_UPDATE_GENESIS")
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}{}",
            String::from_utf8_lossy(&result.stdout),
            String::from_utf8_lossy(&result.stderr)
        );
        return;
    }

    use exact_runner::{DataError, DataSource, Value};
    struct Rust;
    impl DataSource for Rust {
        fn app_id(&self) -> &str {
            "test.embedded.ota"
        }
        fn query(&mut self, name: &str, _: &[Value]) -> Result<Value, DataError> {
            match name {
                "rustOnly" => Ok(Value::str("Rust")),
                _ => Err(DataError::UnknownSource(name.into())),
            }
        }
    }

    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    std::fs::create_dir_all(app.0.join("data/src")).unwrap();
    std::fs::write(
        app.0.join("data/Cargo.toml"),
        "[package]\nname = \"helper-data\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(app.0.join("data/src/lib.rs"), "pub struct Helper;\n").unwrap();
    std::fs::write(
        app.0.join("app.json"),
        serde_json::json!({
            "app": { "id": "test.embedded.ota", "name": "EmbeddedOTA" },
            "deploy": { "store": { "linux": "A" } }
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        app.0.join("app.contract"),
        "component App\n  resource feed = feed() as shape string\n  view\n    text feed\n",
    )
    .unwrap();
    std::fs::write(
        app.0.join("app.ts"),
        "import type { TypeScriptSources, TypeScriptAnswer } from './app.contract.d.ts';\nexport const appId = 'test.embedded.ota';\nexport const grants = '';\nconst sources: TypeScriptSources = { feed: () => 'from ts' };\nexport const answer: TypeScriptAnswer = (source, args, store, storage, native) => sources[source](args, store, storage, native);\n",
    )
    .unwrap();

    // Zero Rust sources with rustMode == "off" admits store.L == "A" automatically.
    let empty_composer = super::Composer {
        rust_sources: vec![],
        compose: Box::new(|module| {
            Box::new(exact_data::Mixed::new(module, Rust, &["feed"], &[]).unwrap())
        }),
    };
    super::build_sources(
        &app.0,
        "linux",
        Some((&Rust, false)),
        Some(empty_composer),
        false,
    )
    .unwrap();
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let compat: serde_json::Value =
        serde_json::from_slice(&std::fs::read(out.join("compat.json")).unwrap()).unwrap();
    assert_eq!(compat["inputs"]["store"]["L"], "A");
    assert_eq!(compat["inputs"]["rustMode"], "off");
    assert!(compat["inputs"]["dataCrate"]["tree"].is_string());

    // Without a declared composer (`build_mixed`), updating is still refused.
    let err = super::build_sources(&app.0, "linux", Some((&Rust, false)), None, false).unwrap_err();
    assert!(err.contains("deploy.store.<platform> = 0"), "{err}");

    // With any Rust-owned source, updating is still refused even when rustMode == "off".
    std::fs::write(
        app.0.join("app.contract"),
        "component App\n  resource feed = feed() as shape string\n  resource r = rustOnly() as shape string\n  view\n    column\n      text feed\n      text r\n",
    )
    .unwrap();
    let owned_composer = super::Composer {
        rust_sources: vec!["rustOnly".into()],
        compose: Box::new(|module| {
            Box::new(exact_data::Mixed::new(module, Rust, &["feed"], &["rustOnly"]).unwrap())
        }),
    };
    let err = super::build_sources(
        &app.0,
        "linux",
        Some((&Rust, false)),
        Some(owned_composer),
        false,
    )
    .unwrap_err();
    assert!(err.contains("deploy.store.<platform> = 0"), "{err}");
}

#[test]
fn tvos_bake_warns_on_tvos_arm_while_ios_bake_stays_quiet() {
    if !exact_js::ENGINE_LINKED {
        return;
    }
    const APP: &str = "EXACT_TEST_TVOS_WARNING_APP";
    if let Some(app) = std::env::var_os(APP) {
        super::bake_outside(std::path::Path::new(&app), "ios").unwrap();
        return;
    }
    let app = Scratch::new(&std::env::temp_dir()).unwrap();
    let out = Scratch::new(&std::env::temp_dir()).unwrap();
    std::fs::write(
        app.0.join("app.json"),
        r#"{"app":{"id":"test.tvos.warn","name":"TvosWarn"},"host":{"web":{},"ios":{}}}"#,
    )
    .unwrap();
    std::fs::write(app.0.join("app.ts"), "export const appId = 'test.tvos.warn';\nexport const grants = '';\nexport const answer = () => { throw new Error('no sources'); };\n").unwrap();
    std::fs::write(
        app.0.join("app.contract"),
        concat!(
            "shape Page\n  platform: string\n",
            "component App\n",
            "  resource page = exactPage() as shape Page\n",
            "  derive ios = page.platform == \"ios\"\n",
            "  view\n",
            "    main\n",
            "      scroll id=\"page\" flex=1\n",
            "        if page.platform == \"tvos\"\n",
            "          view margin-top=\"var(--exact-safe-area-inset-top)\" height=10\n",
            "        view margin-top=(ios ? \"0px\" : \"calc(-56px - var(--exact-safe-area-inset-top))\") height=10\n",
            "        text \"Content\"\n",
        ),
    )
    .unwrap();
    for (target, expected_lines) in [
        (
            "aarch64-apple-tvos-sim",
            &["app.contract:10:", "app.contract:11:"][..],
        ),
        ("aarch64-apple-ios-sim", &[][..]),
    ] {
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "sources_tests::tvos_bake_warns_on_tvos_arm_while_ios_bake_stays_quiet",
                "--nocapture",
            ])
            .env(APP, &app.0)
            .env("OUT_DIR", &out.0)
            .env("TARGET", target)
            .env_remove("CARGO_CFG_TARGET_OS")
            .env_remove("EXACT_UPDATE_TRUST")
            .env_remove("EXACT_BAKED")
            .env_remove("EXACT_RUST_BAKE")
            .output()
            .unwrap();
        let stdout = String::from_utf8(result.stdout).unwrap();
        assert!(
            result.status.success(),
            "{target}: {stdout}\n{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let warned: Vec<_> = stdout
            .lines()
            .filter_map(|line| line.strip_prefix("cargo:warning="))
            .filter(|line| line.contains("[lower-value-moves-reader]"))
            .collect();
        assert_eq!(warned.len(), expected_lines.len(), "{target}: {warned:?}");
        for (line, prefix) in warned.iter().zip(expected_lines) {
            assert!(
                line.contains(prefix),
                "{target}: expected {prefix} in {line}"
            );
        }
    }
}
