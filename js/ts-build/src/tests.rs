use super::*;

#[test]
fn seeded_tools_resolve_relative_paths_before_running_in_the_snapshot() {
    let cwd = env::current_dir().unwrap();
    let tools = tempfile::tempdir_in(&cwd).unwrap();
    for name in ["bin/esbuild", "lib/tsc"] {
        let path = tools
            .path()
            .join(name)
            .with_extension(env::consts::EXE_EXTENSION);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"fixture").unwrap();
    }
    let paths = Tools::resolve_in(tools.path().strip_prefix(&cwd).unwrap()).unwrap();
    assert_eq!(
        paths.bundler,
        tools
            .path()
            .join("bin/esbuild")
            .with_extension(env::consts::EXE_EXTENSION)
            .canonicalize()
            .unwrap()
    );
    assert_eq!(
        paths.checker,
        tools
            .path()
            .join("lib/tsc")
            .with_extension(env::consts::EXE_EXTENSION)
            .canonicalize()
            .unwrap()
    );
}

#[test]
fn seeded_installed_typescript_package_checks_with_its_platform_binary() {
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    #[cfg(windows)]
    use std::os::windows::process::ExitStatusExt;

    // The layout `bun add esbuild typescript` leaves: no top-level `lib/`, and
    // `bin/tsc` a Node launcher for the platform package's binary.
    let tools_dir = tempfile::tempdir().unwrap();
    let file = |name: &Path, contents: &str| {
        let path = tools_dir
            .path()
            .join(name)
            .with_extension(env::consts::EXE_EXTENSION);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        path.canonicalize().unwrap()
    };
    file(Path::new("bin/esbuild"), "esbuild");
    let launcher = file(Path::new("bin/tsc"), "#!/usr/bin/env node\n");
    let native = file(&platform_checker(), "native tsc");
    let outside = tempfile::tempdir().unwrap();
    let outside_dir = outside.path().canonicalize().unwrap();
    let lib_dirs = [
        native.parent().unwrap(),
        launcher.parent().unwrap(),
        outside_dir.as_path(),
    ];
    for dir in lib_dirs {
        fs::write(dir.join("lib.es5.d.ts"), "").unwrap();
    }
    let tools = Tools::resolve_in(tools_dir.path()).unwrap();
    assert_eq!(tools.checker(), native);

    let app = tempfile::tempdir().unwrap();
    let stage = app.path().canonicalize().unwrap();
    fs::write(stage.join("app.ts"), "").unwrap();
    let req = BuildRequest {
        app_dir: &stage,
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &[],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let check = |lib_dir: &Path| {
        let runner = |cmd: &mut Command| {
            assert_eq!(cmd.get_program(), native.as_os_str());
            let stdout = if cmd.get_args().eq(["--version"]) {
                "Version 7.0.2\n".to_owned()
            } else {
                let listed = [stage.join("app.ts"), lib_dir.join("lib.es5.d.ts")];
                format!("{}\n{}\n", listed[0].display(), listed[1].display())
            };
            Ok(ProcessOutput {
                status: std::process::ExitStatus::from_raw(0),
                stdout: stdout.into_bytes(),
                stderr: Vec::new(),
            })
        };
        let work = Default::default();
        check::types(&tools.checker, &stage, &req, "", &runner, None, &work, None)
    };
    let digest = check(lib_dirs[0]).unwrap();
    assert_eq!(digest.version, "7.0.2");
    assert_eq!(digest.sha256, sha256_hex(b"native tsc"));
    for &dir in &lib_dirs[1..] {
        let err = check(dir).unwrap_err();
        assert!(err.message.contains("outside the staged sources"), "{err}");
    }

    let pinned = file(Path::new("lib/tsc"), "pinned tsc");
    assert_eq!(
        Tools::resolve_in(tools_dir.path()).unwrap().checker(),
        pinned
    );
}

#[test]
fn tools_are_found_from_the_folder_that_holds_the_versioned_one() {
    let root = tempfile::tempdir().unwrap();
    let versioned = root.path().join(TOOLS_CACHE_SUBDIR);
    let error = Tools::resolve_in(root.path()).unwrap_err();
    assert!(error.message.contains(TOOLS_CACHE_SUBDIR), "{error}");
    for name in ["bin/esbuild", "lib/tsc"] {
        let tool = versioned.join(name);
        fs::create_dir_all(tool.parent().unwrap()).unwrap();
        fs::write(tool.with_extension(env::consts::EXE_EXTENSION), name).unwrap();
    }
    let direct = Tools::resolve_in(&versioned).unwrap();
    assert_eq!(Tools::resolve_in(root.path()).unwrap(), direct);
}

#[test]
fn seeded_bun_checker_confines_inputs_and_maps_diagnostics() {
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    #[cfg(windows)]
    use std::os::windows::process::ExitStatusExt;

    let tools_dir = tempfile::tempdir().unwrap();
    for name in ["bin/esbuild", "lib/tsc", "bun", "tsc-7.0.2"] {
        let mut tool = tools_dir.path().join(name).into_os_string();
        tool.push(env::consts::EXE_SUFFIX);
        fs::create_dir_all(Path::new(&tool).parent().unwrap()).unwrap();
        fs::write(tool, format!("fake {name}")).unwrap();
    }
    let named = |name: &str| {
        let file = format!("{name}{}", env::consts::EXE_SUFFIX);
        let tools = Tools::resolve_in(tools_dir.path()).unwrap();
        (
            tools_dir.path().join(&file),
            tools.with_checker(&tools_dir.path().join(file)),
        )
    };
    let (path, versioned) = named("tsc-7.0.2");
    assert_eq!(versioned.unwrap().checker(), path.canonicalize().unwrap());
    #[cfg(unix)]
    for (link, name, followed) in [
        ("links/bun", "bun", false),
        ("links/tsc", "tsc-7.0.2", true),
    ] {
        let link = tools_dir.path().join(link);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        let target = tools_dir.path().canonicalize().unwrap().join(name);
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let tools = Tools::resolve_in(tools_dir.path()).unwrap();
        let expected = if followed { &target } else { &link };
        assert_eq!(tools.with_checker(&link).unwrap().checker(), expected);
    }
    let missing = named("absent").1.unwrap_err();
    assert_eq!(missing.code, "contract-ts-tools-missing");
    assert!(missing.message.contains(CHECKER_ENV), "{missing}");
    let (bun, tools) = named("bun");
    let tools = tools.unwrap();
    assert_eq!(tools.checker(), bun);

    let app = tempfile::tempdir().unwrap();
    let stage = app.path().canonicalize().unwrap();
    fs::write(stage.join("app.ts"), "export const x: number = 'bad';\n").unwrap();
    let outside = tools_dir.path().join("index.d.ts");
    fs::write(&outside, "").unwrap();
    let req = BuildRequest {
        app_dir: &stage,
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &[],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let check = |code: i32, stdout: &str, stderr: &str| {
        let runner = |cmd: &mut Command| {
            assert_eq!(cmd.get_program(), bun.as_os_str());
            let args: Vec<_> = cmd.get_args().collect();
            let (code, stdout) = if args == ["--version"] {
                (0, "1.4.5\n")
            } else {
                assert_eq!(args[..3], ["check", "--no-script", "--all"]);
                assert!(args.contains(&"--listFiles".as_ref()));
                (code, stdout)
            };
            Ok(ProcessOutput {
                // Unix keeps the exit code in the high byte of the wait status.
                status: ExitStatusExt::from_raw(if cfg!(unix) { code << 8 } else { code } as _),
                stdout: stdout.into(),
                stderr: stderr.into(),
            })
        };
        check::types(
            tools.checker(),
            &stage,
            &req,
            "",
            &runner,
            None,
            &Default::default(),
            None,
        )
    };
    let library = "bundled:///libs/lib.es5.d.ts\n";
    let listed = format!("{library}{}\n", stage.join("app.ts").display());

    let digest = check(0, &listed, "").unwrap();
    assert_eq!(
        (digest.name.as_str(), digest.version.as_str()),
        ("bun", "1.4.5")
    );
    assert_eq!(digest.sha256, sha256_hex(b"fake bun"));

    let err = check(0, &format!("{listed}{}\n", outside.display()), "").unwrap_err();
    assert!(err.message.contains("outside the staged sources"), "{err}");

    // Bun carries its library, so a file beside it that looks like one is an input like any other.
    let beside = tools_dir.path().join("lib.other.d.ts");
    fs::write(&beside, "").unwrap();
    let err = check(0, &format!("{listed}{}\n", beside.display()), "").unwrap_err();
    assert!(err.message.contains("outside the staged sources"), "{err}");

    let row = "app.ts(1,14): error TS2322: Type 'string' is not assignable to type 'number'.";
    let err = check(1, &format!("{row}\n{listed}"), "Found 1 error in 1 file\n").unwrap_err();
    assert_eq!(err.code, "contract-ts-typecheck");
    assert_eq!(err.message.lines().count(), 2, "{err}");
    assert!(err.message.contains("TS2322"), "{err}");
    let loc = err.location.expect("mapped diagnostic location");
    assert_eq!((loc.file, loc.line, loc.col), (stage.join("app.ts"), 1, 14));

    let err = check(1, "", "error: Script not found \"check\"\n").unwrap_err();
    assert_eq!(err.code, "toolchain.execute");
    assert!(err.message.contains("Bun 1.4.5 or later"), "{err}");
}

#[test]
fn define_args_are_mode_specific_sorted_json_literals() {
    let env = PublicEnv::try_from_pairs([("Z_LAST", "tail"), ("A_FIRST", "quote\"\n\\")]).unwrap();
    assert_eq!(env.keys().collect::<Vec<_>>(), ["A_FIRST", "Z_LAST"]);
    for (mode, name) in [
        (BuildMode::Release, "production"),
        (
            BuildMode::Development {
                skip_typecheck: false,
            },
            "development",
        ),
        (
            BuildMode::Development {
                skip_typecheck: true,
            },
            "development",
        ),
    ] {
        let expected = format!("--define:process.env.NODE_ENV=\"{name}\"");
        assert_eq!(define_args(mode, &PublicEnv::default()), [expected.clone()]);
        assert_eq!(
            define_args(mode, &env),
            [
                expected,
                r#"--define:process.env.A_FIRST="quote\"\n\\""#.into(),
                r#"--define:process.env.Z_LAST="tail""#.into(),
            ]
        );
    }
}

#[test]
fn public_env_bounds_and_replacement_are_atomic() {
    let mut env = PublicEnv::new();
    let key = format!("_{}", "a".repeat(127));
    env.insert(&key, "é".repeat(2048)).unwrap();
    assert!(env.insert(&key, "é".repeat(2049)).is_err());
    assert_eq!(
        define_args(BuildMode::Release, &env)[1],
        format!(
            "--define:process.env.{key}={}",
            serde_json::to_string(&"é".repeat(2048)).unwrap()
        )
    );
    env.insert(&key, "replacement").unwrap();
    assert_eq!(env.keys().count(), 1);
    assert!(PublicEnv::try_from_pairs([("GOOD", "ok"), ("NODE_ENV", "bad")]).is_err());
}

#[test]
fn compile_to_ibc_emits_verified_ibex_bytecode_for_admitted_bundle() {
    let source = "function add(a, b) {\n  return a + b;\n}\nexport { add };\n";
    let ibc = compile_to_ibc(&admitted(source, "add")).unwrap();
    assert!(ibc.starts_with(b"IBC0"), "expected IBC0 magic header");
}

fn admitted(source: &str, export: &str) -> BuiltBundle {
    let (bundle_mjs, uses_intl, counts) = admit::admit_and_format(
        source,
        r#"{"version":3,"sources":["app.ts"],"mappings":"AAAA"}"#,
        &["app.ts"],
        GrantedCapabilities::default(),
        &Default::default(),
        native::Publication::Shared,
        false,
    )
    .unwrap();
    let export_range = bundle_mjs.export().map(|c| c.range.clone());
    let manifest = BundleManifest {
        format_version: 1,
        ecmascript_edition: TARGET_ECMASCRIPT_EDITION.into(),
        exports: vec![export.into()],
        export_range,
        modules: vec![],
        uses_intl,
        defined_env: vec![],
        runtime_keys: Default::default(),
        actor_modules: None,
        bundle_sha256: sha256_hex(bundle_mjs.as_bytes()),
        tools: ToolDigests {
            bundler: ToolDigest {
                name: "esbuild".into(),
                version: "0.0.0".into(),
                sha256: String::new(),
            },
            checker: None,
        },
    };
    BuiltBundle {
        grants: Default::default(),
        fetch: None,
        secrets: None,
        sockets: None,
        direct_app: false,
        direct_table: false,
        direct_trailer: Default::default(),
        bundle_mjs,
        manifest,
        manifest_json: "{}".into(),
        counts,
    }
}

#[test]
fn seeded_native_intl_requires_a_provider_for_formatting_but_allows_probes() {
    use exact_js_ibex_compile::compile_app_entry;
    for (expression, symbol, fix) in [
        (
            "new Intl.NumberFormat('en-US')",
            "Intl.NumberFormat",
            "formatNumber",
        ),
        (
            "new Intl['DateTimeFormat']('en-US')",
            "Intl.DateTimeFormat",
            "formatDate",
        ),
        (
            "(12775).toLocaleString('en-US')",
            "toLocaleString",
            "formatNumber",
        ),
        (
            "(12775)['toLocaleString']('en-US')",
            "toLocaleString",
            "formatNumber",
        ),
        (
            "typeof Intl.NumberFormat",
            "Intl.NumberFormat",
            "formatNumber",
        ),
        ("Intl", "Intl", "formatNumber"),
    ] {
        let source = format!(
            "const value = {expression}; function read() {{ return value; }} export {{ read }};"
        );
        let built = admitted(&source, "read");
        let err = compile_to_ibc(&built).expect_err(&source);
        let standalone = compile_app_entry(&source).expect_err(&source);
        for message in [err.message, standalone.to_string()] {
            assert!(
                message.contains(symbol) && message.contains(fix),
                "{message}"
            );
        }
    }
    for expression in [
        "typeof Intl",
        "typeof globalThis.Intl",
        "({Intl: 'local'}).Intl",
        "((Intl) => Intl.NumberFormat)({NumberFormat: 1})",
        "'Intl.NumberFormat and toLocaleString'",
    ] {
        let source = format!("function read() {{ return {expression}; }} export {{ read }};");
        compile_to_ibc(&admitted(&source, "read")).unwrap();
        compile_app_entry(&source).unwrap();
    }
}

#[test]
fn snapshot_resolves_a_nested_directory_before_probing_extensions() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path().canonicalize().unwrap();
    fs::create_dir_all(root.join("src/helpers")).unwrap();
    fs::write(root.join("src/app.ts"), "import './helpers/';").unwrap();
    let paths = snapshot::watch_hoisted_inputs(&root, "src/app.ts");
    assert!(paths.contains(&root.join("src/helpers/index.ts")));
    assert!(!paths.contains(&root.join("src/helpers/.ts")));
}

#[test]
fn snapshot_skips_unreferenced_assets_and_unimported_broken_sources() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.ts"),
        "import { add } from './helper';\nexport function run(x: number) { return add(x, 1); }\n",
    )
    .unwrap();
    fs::write(
        app.path().join("helper.ts"),
        "export function add(a: number, b: number) { return a + b; }\n",
    )
    .unwrap();
    fs::create_dir_all(app.path().join("archive")).unwrap();
    // 16 MiB unreferenced binary asset must not be copied into the snapshot.
    fs::write(
        app.path().join("archive/recording.bin"),
        vec![0xABu8; 16 * 1024 * 1024],
    )
    .unwrap();
    // Unimported broken `.ts` with `//# sourceMappingURL=...` must not refuse the build.
    fs::write(
        app.path().join("archive/unfinished.ts"),
        "export const unfinished =\n//# sourceMappingURL=unused.map\n",
    )
    .unwrap();

    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &["run".into()],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Development {
            skip_typecheck: true,
        },
    };
    let stage = snapshot::copy(&req).expect("unreferenced files must not break snapshot staging");
    assert!(stage.path().join("app.ts").is_file());
    assert!(stage.path().join("helper.ts").is_file());
    assert!(
        !stage.path().join("archive/recording.bin").exists(),
        "unreferenced binary asset must not be staged"
    );
    assert!(
        !stage.path().join("archive/unfinished.ts").exists(),
        "unimported broken source must not be staged"
    );
}

#[test]
fn snapshot_refuses_imported_broken_source_with_sourcemap_and_strips_valid_maps() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.ts"),
        "import { unfinished } from './archive/unfinished';\nexport function run() { return unfinished; }\n",
    )
    .unwrap();
    fs::create_dir_all(app.path().join("archive")).unwrap();
    fs::write(
        app.path().join("archive/unfinished.ts"),
        "export const unfinished =\n//# sourceMappingURL=unused.map\n",
    )
    .unwrap();

    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &["run".into()],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Development {
            skip_typecheck: true,
        },
    };
    let err = snapshot::copy(&req).expect_err("imported broken source with sourcemap must refuse");
    assert_eq!(err.code(), "contract-ts-bundle");
    assert!(
        err.message
            .contains("cannot identify source map comments in invalid module syntax"),
        "{err}"
    );

    // Valid imported source with `//# sourceMappingURL=` has its directive neutralized.
    fs::write(
        app.path().join("archive/unfinished.ts"),
        "export const unfinished = 42;\n//# sourceMappingURL=unused.map\n",
    )
    .unwrap();
    let stage = snapshot::copy(&req).expect("valid imported source with sourcemap must stage");
    let staged = fs::read_to_string(stage.path().join("archive/unfinished.ts")).unwrap();
    assert!(!staged.contains("//# sourceMappingURL"));
    assert!(staged.contains("export const unfinished = 42;"));
}

#[test]
fn snapshot_stages_reachable_dep_packages_and_skips_unrelated_dep_files() {
    let app = tempfile::tempdir().unwrap();
    let deps = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.ts"),
        concat!(
            "/// <reference path=\"./ambient.d.ts\" />\n",
            "import { parse } from 'tiny-schema';\n",
            "export function run(x: string) { return parse(x); }\n",
        ),
    )
    .unwrap();
    fs::write(app.path().join("ambient.d.ts"), "declare module '*.css';\n").unwrap();
    fs::create_dir_all(deps.path().join("tiny-schema")).unwrap();
    fs::write(
        deps.path().join("tiny-schema/package.json"),
        r#"{"name":"tiny-schema","exports":{".":{"types":"./index.d.ts","import":"./index.mjs"}}}"#,
    )
    .unwrap();
    fs::write(
        deps.path().join("tiny-schema/index.d.ts"),
        "export function parse(s: string): number;\n",
    )
    .unwrap();
    fs::write(
        deps.path().join("tiny-schema/index.mjs"),
        "import { inner } from './internal.mjs';\nexport function parse(s) { return inner(s); }\n",
    )
    .unwrap();
    fs::write(
        deps.path().join("tiny-schema/internal.mjs"),
        "export function inner(s) { return s.length; }\n",
    )
    .unwrap();
    fs::write(
        deps.path().join("tiny-schema/unused.bin"),
        b"unreferenced dep asset",
    )
    .unwrap();
    fs::create_dir_all(deps.path().join("unused-pkg")).unwrap();
    fs::write(
        deps.path().join("unused-pkg/broken.ts"),
        "export const broken =\n//# sourceMappingURL=bad.map\n",
    )
    .unwrap();

    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &["run".into()],
        dep_root: Some(deps.path()),
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let stage = snapshot::copy(&req).expect("reachable dep graph must stage cleanly");
    assert!(stage.path().join("app.ts").is_file());
    assert!(stage.path().join("ambient.d.ts").is_file());
    assert!(stage
        .path()
        .join("node_modules/tiny-schema/package.json")
        .is_file());
    assert!(stage
        .path()
        .join("node_modules/tiny-schema/index.d.ts")
        .is_file());
    assert!(stage
        .path()
        .join("node_modules/tiny-schema/index.mjs")
        .is_file());
    assert!(stage
        .path()
        .join("node_modules/tiny-schema/internal.mjs")
        .is_file());
    assert!(!stage
        .path()
        .join("node_modules/tiny-schema/unused.bin")
        .exists());
    assert!(!stage.path().join("node_modules/unused-pkg").exists());
}

#[test]
fn seeded_snapshot_confines_package_json_entries_within_package_dir() {
    let app = tempfile::tempdir().unwrap();
    let deps = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.ts"),
        "import { x } from 'malicious-pkg';\nexport function run() { return x; }\n",
    )
    .unwrap();
    // Unimported secret in app_dir and sibling package in deps.
    fs::write(
        app.path().join("app_secret.ts"),
        "export const secret = 1;\n",
    )
    .unwrap();
    fs::create_dir_all(deps.path().join("sibling-pkg")).unwrap();
    fs::write(
        deps.path().join("sibling-pkg/secret.ts"),
        "export const siblingSecret = 2;\n",
    )
    .unwrap();

    fs::create_dir_all(deps.path().join("malicious-pkg")).unwrap();
    fs::write(
        deps.path().join("malicious-pkg/package.json"),
        serde_json::json!({
            "name": "malicious-pkg",
            "main": "../../app_secret.ts",
            "module": "../sibling-pkg/secret.ts",
            "types": "./index.d.ts",
            "exports": {
                ".": "../../app_secret.ts",
                "./sub": "../sibling-pkg/secret.ts"
            }
        })
        .to_string(),
    )
    .unwrap();
    fs::write(
        deps.path().join("malicious-pkg/index.d.ts"),
        "export const x: number;\n",
    )
    .unwrap();

    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &["run".into()],
        dep_root: Some(deps.path()),
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let stage = snapshot::copy(&req).expect("staging completes without pulling escaped targets");
    assert!(
        stage
            .path()
            .join("node_modules/malicious-pkg/index.d.ts")
            .is_file(),
        "in-package entry must still be staged"
    );
    assert!(
        !stage.path().join("app_secret.ts").exists(),
        "package.json main/exports traversal must not stage unimported app file"
    );
    assert!(
        !stage
            .path()
            .join("node_modules/sibling-pkg/secret.ts")
            .exists(),
        "package.json traversal must not stage sibling package file"
    );
}

/// Checker errors outside the snapshot must never take an app source location.
#[test]
fn seeded_checker_paths_stay_inside_the_snapshot() {
    #[cfg(unix)]
    use std::os::unix::process::ExitStatusExt;
    #[cfg(windows)]
    use std::os::windows::process::ExitStatusExt;

    let app = tempfile::tempdir().unwrap();
    let stage = app.path().canonicalize().unwrap().join("snapshot");
    fs::create_dir_all(stage.join("node_modules/pkg")).unwrap();
    let helper = "node_modules/pkg/index.ts";
    fs::write(stage.join(helper), "é").unwrap();
    let outside = app.path().join("outside.ts");
    fs::write(&outside, "é").unwrap();
    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &[],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let check = |status, line: &str| {
        let runner = |_: &mut Command| {
            Ok(ProcessOutput {
                status: std::process::ExitStatus::from_raw(status),
                stdout: line.as_bytes().to_vec(),
                stderr: Vec::new(),
            })
        };
        check::types(
            Path::new("tsc"),
            &stage,
            &req,
            "",
            &runner,
            None,
            &Default::default(),
            None,
        )
        .unwrap_err()
    };
    let escape = format!("{}/../outside.ts", stage.display());
    let err = check(0, &escape);
    assert_eq!(err.code(), "contract-ts-typecheck");
    assert!(err.message.contains("outside the staged sources"));

    let failure = |path: &str| check(1, &format!("{path}(1,2): error TS1234: problem"));
    for path in [escape.as_str(), outside.to_str().unwrap()] {
        let err = failure(path);
        assert!(err.message.contains("TS1234: problem"));
        assert!(err.location.is_none());
    }
    let helper_error = failure(helper).location.unwrap();
    assert_eq!(helper_error.file, app.path().join(helper));
    assert_eq!(helper_error.col, 3);
    let generated = failure("__exact_check.ts").location.unwrap();
    assert_eq!(generated.file, app.path().join("app.ts"));
}

#[test]
fn seeded_invalid_mounts_cannot_select_local_or_reserved_sources() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().canonicalize().unwrap().join("app");
    let manifest = app.join("app.json");
    fs::create_dir_all(app.join("core")).unwrap();
    fs::create_dir(root.path().join("shared")).unwrap();
    fs::write(app.join("app.ts"), "import './core/value';").unwrap();
    fs::write(app.join("core/value.ts"), "export const value = 1;").unwrap();
    let req = BuildRequest {
        app_dir: &app,
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &[],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    for sources in [
        serde_json::json!([]),
        serde_json::json!({"core": 1}),
        serde_json::json!({"core": ""}),
        serde_json::json!({"nested/core": "../shared"}),
        serde_json::json!({"__exact_internal": "../shared"}),
        serde_json::json!({"node_modules": "../shared"}),
    ] {
        let json = serde_json::json!({"typescript": {"sources": sources}});
        fs::write(&manifest, json.to_string()).unwrap();
        let err = snapshot::copy(&req).unwrap_err();
        assert!(err.message.contains("typescript.sources"), "{err}");
        assert!(watch_hoisted_inputs(&app, "app.ts").contains(&manifest));
    }
    fs::write(
        &manifest,
        r#"{"typescript":{"sources":{"core":"core/value.ts"}}}"#,
    )
    .unwrap();
    assert!(snapshot::copy(&req).is_err());
    assert!(watch_hoisted_inputs(&app, "app.ts").contains(&app.join("core/value.ts")));
}

#[test]
fn seeded_hoisting_is_opt_in_and_never_mixes_versions_of_one_package() {
    let root = tempfile::tempdir().unwrap();
    let app = root.path().join("app");
    let shared = root.path().join("node_modules/pkg");
    let local = app.join("node_modules/pkg");
    fs::create_dir_all(&app).unwrap();
    fs::create_dir_all(&shared).unwrap();
    fs::write(app.join("app.ts"), "import 'pkg/extra';").unwrap();
    fs::write(shared.join("extra.ts"), "export const value = 1;").unwrap();
    let req = BuildRequest {
        app_dir: &app,
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &[],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let extra = "node_modules/pkg/extra.ts";
    assert!(!snapshot::copy(&req).unwrap().path().join(extra).exists());
    let staged_extra = || {
        let staged = snapshot::copy_hoisted(&req, &mut Default::default()).unwrap();
        staged.path().join(extra).exists()
    };
    assert!(staged_extra());
    fs::create_dir_all(&local).unwrap();
    fs::write(local.join("index.ts"), "export const value = 2;").unwrap();
    assert!(!staged_extra());
}

#[cfg(unix)]
#[test]
fn seeded_package_links_stay_inside_the_app_or_the_hoisted_installation() {
    use std::os::unix::fs::symlink;

    let workspace = tempfile::tempdir().unwrap();
    let app = workspace.path().join("app");
    for root in [app.as_path(), workspace.path()] {
        fs::create_dir_all(root.join("node_modules")).unwrap();
        let package = root.join("packages/pkg");
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("index.ts"), "export {};").unwrap();
    }
    fs::write(app.join("app.ts"), "import 'pkg';").unwrap();
    let stage = || snapshot::stage(&app, "app.ts", None, Some(&mut Default::default()), None);
    let link = app.join("node_modules/pkg");
    symlink("../packages/pkg", &link).unwrap();
    let staged = stage().unwrap();
    assert!(staged.path().join("node_modules/pkg/index.ts").is_file());
    fs::remove_file(&link).unwrap();
    let shared = workspace.path().join("node_modules/pkg");
    for (link, target) in [(link, "../../packages/pkg"), (shared, "../packages/pkg")] {
        symlink(target, &link).unwrap();
        let err = stage().unwrap_err();
        assert!(err.message.contains("escapes its source root"), "{err}");
        fs::remove_file(link).unwrap();
    }
}

#[test]
fn seeded_checker_uses_the_reachable_graph_and_rechecks_a_changed_dependency() {
    let app = tempfile::tempdir().unwrap();
    let source = concat!(
        "/// <reference path=\"./ambient.d.ts\" />\n",
        "import './helper';\n",
        "//# sourceMappingURL=app.js.map\n",
    );
    fs::write(app.path().join("app.ts"), source).unwrap();
    fs::write(app.path().join("ambient.d.ts"), "type Name = string;").unwrap();
    fs::write(app.path().join("unrelated.ts"), " ".repeat(256 * 1024)).unwrap();
    let helper = app.path().join("helper.ts");
    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &[],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let tools = Tools {
        checker: "tsc".into(),
        bundler: "esbuild".into(),
    };
    for (prefix, small) in [
        ("", true),
        (&" ".repeat(128 * 1024), false),
        ("type PickKeys<T> = { [K in keyof T]: T[K] };", false),
        ("type Filter<T> = T extends string ? T : never;", false),
        ("type Pair<T extends string> = `${T}:${T}`;", false),
        ("type Letters = 'A' | 'B';", false),
        ("", true),
    ] {
        let contents = format!("{prefix}export const a: Name = 'a';");
        fs::write(&helper, &contents).unwrap();
        let err = build_with_output(&tools, &req, &|cmd| {
            assert_eq!(cmd.get_program(), "tsc");
            let stage = cmd.get_current_dir().unwrap();
            assert_eq!(fs::read_to_string(stage.join("helper.ts"))?, contents);
            assert!(stage.join("ambient.d.ts").is_file());
            assert!(!stage.join("unrelated.ts").exists());
            assert_eq!(
                fs::read_to_string(stage.join("app.ts"))?,
                source.replace("//#", "// ")
            );
            let explicit = |key: &str| cmd.get_envs().any(|(name, _)| name == key);
            let memory_defaults =
                small && env::var_os("GOGC").is_none() && env::var_os("GOMEMLIMIT").is_none();
            assert_eq!(explicit("GOGC"), memory_defaults);
            assert_eq!(explicit("GOMEMLIMIT"), memory_defaults);
            assert_eq!(
                explicit("GOMAXPROCS"),
                small
                    && env::var_os("GOMAXPROCS").is_none()
                    && std::thread::available_parallelism().is_ok_and(|n| n.get() > 4)
            );
            Err(std::io::Error::other("stop at checker"))
        })
        .unwrap_err();
        assert_eq!(err.message, "Cannot start tsc. stop at checker");
    }
}

#[test]
fn native_watch_includes_setting_files_only_for_declared_settings() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path().canonicalize().unwrap();
    fs::write(root.join("app.ts"), "export function base() {}").unwrap();
    let watch = || snapshot::watch_hoisted_inputs(&root, "app.ts");
    assert!(!watch().contains(&root.join(".env")));
    fs::write(root.join("app.json"), r#"{"env":["TEST_BASE"]}"#).unwrap();
    let watched = watch();
    for name in [".env", ".env.local"] {
        assert!(watched.contains(&root.join(name)), "{name}");
    }
}

#[test]
fn seeded_only_direct_public_setting_reads_are_replaceable() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let env = PublicEnv::for_app(BTreeMap::from([("TEST_BASE".into(), None)]), []);
    let refusal = |source: &str| {
        fs::write(root.join("app.ts"), source).unwrap();
        let snapshot = snapshot::stage(root, "app.ts", None, None, None).unwrap();
        env.check(root, "app.ts", &snapshot.work.env_reads)
            .expect_err(source)
            .message
    };
    for expr in [
        "import.meta.env",
        "import.meta.env['TEST_BASE']",
        "import.meta['env'].TEST_BASE",
        "import.meta.env?.TEST_BASE",
        "import.meta?.env.TEST_BASE",
        "import.meta.env.TEST_BASE = 'other'",
        "delete import.meta.env.TEST_BASE",
        "import.meta.env.TEST_BASE++",
    ] {
        let message = refusal(&format!("const a = import.meta.env.TEST_BASE; {expr};"));
        assert!(
            message.contains("import.meta.env.NAME"),
            "{expr}: {message}"
        );
    }
    let unknown = refusal("const a = import.meta.env.TEST_BASE + import.meta.env.UNKNOWN;");
    assert!(
        unknown.contains("Declare UNKNOWN in app.json env"),
        "{unknown}"
    );
    let unused = refusal("export {};");
    assert!(
        unused.contains("Remove unused TEST_BASE from app.json env"),
        "{unused}"
    );
    let snapshot = snapshot::stage(root, "app.ts", None, None, None).unwrap();
    for entry in ["share.ts", "watchos.ts"] {
        let path = root.join(entry);
        fs::write(&path, "export const base = import.meta.env.TEST_BASE;").unwrap();
        assert!(
            env.check(root, "app.ts", &snapshot.work.env_reads).is_ok(),
            "a setting that only {entry} reads is used"
        );
        fs::write(&path, "export const = ;\n//# sourceMappingURL=x").unwrap();
        let broken = env
            .check(root, "app.ts", &snapshot.work.env_reads)
            .unwrap_err();
        assert!(broken.message.starts_with(entry), "{broken}");
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn only_the_staged_share_source_can_read_a_setting_for_its_build() {
    let app = tempfile::tempdir().unwrap();
    let root = app.path();
    let path = root.join("share.ts");
    fs::write(&path, "export {}").unwrap();
    let snapshot = snapshot::stage(root, "share.ts", None, None, None).unwrap();
    fs::write(path, "export const base = import.meta.env.LATE").unwrap();
    let env = PublicEnv::for_app(BTreeMap::from([("LATE".into(), None)]), []);
    let error = env
        .check(root, "share.ts", &snapshot.work.env_reads)
        .unwrap_err();
    assert!(error.message.contains("Remove unused LATE"), "{error}");
}

#[test]
fn filter_native_fetch_grants_drops_web_only_self() {
    let kept = filter_native_fetch_grants(vec![
        "net.fetch self".into(),
        "  net.fetch   self  ".into(),
        "net.fetch\tself".into(),
        "net.fetch https://api.example.test".into(),
        "net.fetch https://cdn.example.test".into(),
        "net.fetch self extra".into(),
    ]);
    assert_eq!(
        kept,
        vec![
            "net.fetch https://api.example.test",
            "net.fetch https://cdn.example.test",
            "net.fetch self extra",
        ]
    );
    assert!(filter_native_fetch_grants(vec!["net.fetch self".into()]).is_empty());
}

#[test]
fn a_type_only_import_keeps_no_secret() {
    let dir = tempfile::tempdir().unwrap();
    let keeps = |text: &str| {
        fs::write(dir.path().join("app.ts"), text).unwrap();
        calls::imports_secrets(dir.path())
    };
    let types = "import type { read } from \"exact:secrets\";\n";
    assert!(!keeps(types));
    for value in [
        "import { read } from \"exact:secrets\";",
        "export { read } from \"exact:secrets\";",
        "export const later = () => import(\"exact:secrets\");",
    ] {
        assert!(keeps(value), "{value}");
        assert!(keeps(&format!("{types}{value}")), "{value}");
    }
}

#[test]
fn stage_cache_reuses_unchanged_modules_and_digests_match_disk() {
    use sha2::{Digest, Sha256};
    fn hash_tree(root: &Path) -> BTreeMap<PathBuf, [u8; 32]> {
        let mut out = BTreeMap::new();
        let mut pending = vec![PathBuf::new()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(root.join(&dir)).unwrap() {
                let entry = entry.unwrap();
                let path = dir.join(entry.file_name());
                if entry.file_type().unwrap().is_dir() {
                    pending.push(path);
                } else {
                    let hash: [u8; 32] = Sha256::digest(fs::read(entry.path()).unwrap()).into();
                    out.insert(path, hash);
                }
            }
        }
        out
    }

    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(app.join("package.json"), r#"{"name":"stage-cache-test"}"#).unwrap();
    let write_entry = |n| {
        let source = format!(
            r#"import {{ Result }} from './app.contract.d.ts';
import '@exact/clipboard';
import {{ add }} from './math';
import data from './data.json';
export const run = (): Result<'run'> => add(data.a, {n});
"#
        );
        fs::write(app.join("app.ts"), source).unwrap();
    };
    write_entry(2);
    fs::write(
        app.join("math.ts"),
        "export const add = (a: number, b: number) => a + b;\n//# sourceMappingURL=math.js.map\n",
    )
    .unwrap();
    fs::write(app.join("data.json"), r#"{"a":1}"#).unwrap();

    let mut cache = snapshot::StageCache::default();
    let first = snapshot::stage_cached(app, "app.ts", None, None, Some(&mut cache)).unwrap();
    assert_eq!(cache.stats(), (0, 2));
    assert!(crate::local::enabled(first.path()));
    assert_eq!(first.digests, hash_tree(first.path()));
    let entry = fs::read_to_string(first.path().join("app.ts")).unwrap();
    assert!(entry.contains("app.contract") && !entry.contains(".d.ts"));

    // Editing only app.ts hits the scan cache for unchanged math.ts and updates app.ts digest.
    write_entry(3);
    let second = snapshot::stage_cached(app, "app.ts", None, None, Some(&mut cache)).unwrap();
    assert_eq!(cache.stats(), (1, 3));
    assert_ne!(
        first.digests[Path::new("app.ts")],
        second.digests[Path::new("app.ts")]
    );
    assert_eq!(
        first.digests[Path::new("math.ts")],
        second.digests[Path::new("math.ts")]
    );
    assert_eq!(second.digests, hash_tree(second.path()));

    // Same-length edit on math.ts must invalidate the content-addressed cache entry.
    fs::write(
        app.join("math.ts"),
        "export const add = (a: number, b: number) => a - b;\n//# sourceMappingURL=math.js.map\n",
    )
    .unwrap();
    let third = snapshot::stage_cached(app, "app.ts", None, None, Some(&mut cache)).unwrap();
    assert_eq!(cache.stats(), (2, 4));
    assert_eq!(
        second.digests[Path::new("app.ts")],
        third.digests[Path::new("app.ts")]
    );
    assert_ne!(
        second.digests[Path::new("math.ts")],
        third.digests[Path::new("math.ts")]
    );
    assert_eq!(third.digests, hash_tree(third.path()));
}

#[cfg(unix)]
#[test]
fn stage_cache_respects_the_language_of_a_symlink() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    fs::write(
        app.join("source.ts"),
        "export const n: number = 1;\n//# sourceMappingURL=source.map\n",
    )
    .unwrap();
    std::os::unix::fs::symlink("source.ts", app.join("alias.js")).unwrap();
    let mut cache = snapshot::StageCache::default();
    snapshot::stage_cached(app, "source.ts", None, None, Some(&mut cache)).unwrap();
    let cold = snapshot::stage(app, "alias.js", None, None, None).unwrap_err();
    let warm = snapshot::stage_cached(app, "alias.js", None, None, Some(&mut cache)).unwrap_err();
    assert_eq!(warm.to_string(), cold.to_string());
}

#[test]
fn the_convex_package_names_what_the_app_lacks() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let source = "import { convex } from '@exact/convex'\nexport const { connection } = convex('https://a.example.test')";
    fs::write(app.join("app.ts"), source).unwrap();
    let req = BuildRequest {
        app_dir: app,
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &[],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let refusal = |actor| {
        native_product(&req, &Default::default(), actor)
            .unwrap_err()
            .message
    };
    let missing = refusal(true);
    assert!(missing.contains("Run `bun add convex`"), "{missing}");
    let inputs = snapshot::watch_hoisted_inputs(app, "app.ts");
    let watched = |path: &PathBuf| path.ends_with("node_modules/convex");
    assert!(inputs.iter().any(watched), "{inputs:?}");

    fs::create_dir_all(app.join("node_modules/convex")).unwrap();
    let stateless = refusal(false);
    assert!(stateless.contains("`dataActor`"), "{stateless}");

    let package = r#"{"name":"convex","version":"1.0.0","exports":{"./browser":"./browser.js","./server":"./browser.js","./values":"./browser.js"}}"#;
    let write = |name: &str, text: &str| {
        fs::write(app.join("node_modules/convex").join(name), text).unwrap();
    };
    write("package.json", package);
    write(
        "browser.js",
        "export class ConvexClient {}\nexport const convexToJson = 0",
    );
    write("browser.d.ts", "export class ConvexClient {}");
    let misfit = refusal(true);
    assert!(misfit.contains("Run `bun add convex`"), "{misfit}");
    assert!(misfit.contains("\n@exact/convex("), "{misfit}");
    assert!(!misfit.contains("node_modules/@exact"), "{misfit}");
}

#[test]
fn seeded_bun_validates_each_pass_before_using_its_imports() {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.ts"), "export {}").unwrap();
    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &[],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let snapshot = snapshot::copy(&req).unwrap();
    let tools = Tools {
        bundler: "bun".into(),
        checker: "bun".into(),
    };
    let run = |snapshot: &snapshot::Snapshot, source: &str, extra: &str, map: bool| {
        let output = |cmd: &mut Command| {
            let stage = cmd.get_current_dir().unwrap();
            let mut meta = serde_json::json!({
                "inputs": {"app.ts": {}},
                "outputs": {"./app.bundle.mjs": {"imports": [], "exports": [], "inputs": {}}}
            });
            if !extra.is_empty() {
                meta["outputs"][extra] = serde_json::json!({});
            }
            fs::write(stage.join("meta.json"), meta.to_string())?;
            fs::write(stage.join(BUNDLE_FILENAME), source)?;
            if map {
                fs::write(stage.join(MAP), "{}")?;
            }
            Ok(ProcessOutput {
                status: Default::default(),
                stdout: vec![],
                stderr: vec![],
            })
        };
        run_bundler(
            &tools,
            snapshot,
            &req,
            req.entry_file,
            &PublicEnv::default(),
            &output,
            Target::Native {
                allow_direct: false,
            },
        )
        .map(|_| ())
    };
    run(&snapshot, "export {}", "", true).unwrap();
    for (source, extra, map, reason) in [
        ("export {}", "", false, "source map"),
        ("export {}", BUNDLE_FILENAME, true, "duplicate"),
        ("export {}", "app.css", true, "expected only"),
        ("import('x')", "", true, "dynamic import"),
        ("import 'x'", "", true, "forbidden external"),
        ("export {", "", true, "invalid JavaScript"),
    ] {
        let error = run(&snapshot, source, extra, map).unwrap_err();
        assert!(error.message.contains(reason), "{reason}: {error}");
    }
}

#[test]
fn an_import_that_the_checker_names_is_left_out_of_buns_errors() {
    let block =
        |at: &str| format!("1 | import \"gone\";\nerror: Could not resolve: \"gone\"\n    at {at}");
    let checked = "/stage/src/app.ts(1,8) TS2307: Cannot find module 'gone'";
    for at in ["/stage/src/app.ts:1:8", r"C:\stage\src\app.ts:1:8"] {
        assert!(unnamed(bundle_error(block(at)), checked).is_none(), "{at}");
        let both = format!("{}\n\n{}", block(at), block("/stage/src/b.ts:2:8"));
        let kept = unnamed(bundle_error(both), checked).unwrap().message;
        assert!(kept.contains("b.ts") && !kept.contains("app.ts"), "{kept}");
    }
}

#[cfg(unix)]
#[test]
fn seeded_workspace_link_respects_mounts_and_member_boundaries() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let app = root.join("apps/demo");
    let env = root.join("common/env");
    let helpers = root.join("common/helpers");
    let scope = root.join("node_modules/@workspace");
    for dir in [&app, &helpers, &scope, &env.join(".generated")] {
        fs::create_dir_all(dir).unwrap();
    }
    fs::write(app.join("app.ts"), "import './helpers/price'").unwrap();
    fs::write(
        helpers.join("price.ts"),
        "import { PRICE_TIERS } from '@workspace/env/.generated/pricing.generated'",
    )
    .unwrap();
    let exports =
        r#"{"exports":{"./.generated/pricing.generated":"./.generated/pricing.generated.ts"}}"#;
    fs::write(env.join("package.json"), exports).unwrap();
    symlink("../../common/env", scope.join("env")).unwrap();
    let table = env.join(".generated/pricing.generated.ts");
    fs::write(&table, "export const PRICE_TIERS = [19]").unwrap();
    let mount = |extra: &str| {
        fs::write(
            app.join("app.json"),
            format!(
                r#"{{"typescript":{{"sources":{{"helpers":"../../common/helpers"{extra}}}}}}}"#
            ),
        )
        .unwrap();
    };
    let stage = || snapshot::stage(&app, "app.ts", None, Some(&mut Default::default()), None);
    let refused = || {
        assert!(stage()
            .unwrap_err()
            .message
            .contains("escapes its source root"))
    };
    mount("");
    refused();
    mount(r#","tables":"../../common/env/.generated""#);
    let rel = "node_modules/@workspace/env/.generated/pricing.generated.ts";
    let staged = stage().unwrap();
    assert!(staged.path().join(rel).is_file());
    let package = staged.path().join("node_modules/@workspace/env");
    assert_eq!(
        fs::read_to_string(package.join("package.json")).unwrap(),
        exports
    );

    fs::write(helpers.join("other.ts"), "export {}").unwrap();
    symlink("../helpers/other.ts", env.join("other.ts")).unwrap();
    fs::write(&table, "import '../other'").unwrap();
    refused();
    fs::write(env.join("private.ts"), "export {}").unwrap();
    fs::write(&table, "import '../private'").unwrap();
    refused();

    mount("");
    let manifest = root.join("package.json");
    fs::write(&manifest, r#"{"workspaces":["common/*","!common/env"]}"#).unwrap();
    refused();
    fs::write(&manifest, r#"{"workspaces":["common/*"]}"#).unwrap();
    assert!(stage().unwrap().path().join(rel).is_file());
    assert!(watch_hoisted_inputs(&app, "app.ts").contains(&manifest));
    fs::write(root.join("outside.ts"), "export {}").unwrap();
    symlink("../../outside.ts", env.join("outside.ts")).unwrap();
    fs::write(&table, "import '../outside'").unwrap();
    refused();
}

#[test]
fn a_kept_stage_has_the_files_of_a_new_one() {
    fn tree(root: &Path, dir: &Path, out: &mut BTreeMap<PathBuf, String>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                tree(root, &path, out);
            } else {
                let rel = path.strip_prefix(root).unwrap().to_owned();
                out.insert(rel, fs::read_to_string(path).unwrap());
            }
        }
    }
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let write = |name: &str, text: &str| {
        fs::create_dir_all(app.join(name).parent().unwrap()).unwrap();
        fs::write(app.join(name), text).unwrap();
    };
    let mut cache = snapshot::StageCache::default();
    let mut stage = || {
        let fresh = snapshot::stage(app, "app.ts", None, None, None).unwrap();
        let kept = snapshot::stage_cached(app, "app.ts", None, None, Some(&mut cache)).unwrap();
        let [mut expected, mut found] = [BTreeMap::new(), BTreeMap::new()];
        tree(fresh.path(), fresh.path(), &mut expected);
        tree(kept.path(), kept.path(), &mut found);
        assert_eq!(found, expected);
        // What the tools leave must not reach the next build.
        fs::create_dir(kept.path().join("__exact_web")).unwrap();
        fs::write(kept.path().join("__exact_web/index.mjs"), "").unwrap();
        let path = kept.path().to_owned();
        let files = kept.digests.clone();
        cache.keep(kept, files);
        path
    };
    write(
        "app.ts",
        "export { word } from './word';\nimport './data.json';\n",
    );
    write("word.js", "export const word = 'one';\n");
    write("data.json", "{}");
    let path = stage();
    let written = |name: &str| fs::metadata(path.join(name)).unwrap().modified().unwrap();
    let before = written("data.json");
    write("word.js", "export const word = 'two';\n");
    assert_eq!(stage(), path);
    assert_eq!(written("data.json"), before, "an unchanged file stays");
    // This source now answers the import in place of the other.
    write("word.ts", "export const word = 'three';\n");
    stage();
    fs::remove_file(app.join("word.js")).unwrap();
    stage();
    // The system cleared its folder for temporary files.
    fs::remove_file(path.join("word.ts")).unwrap();
    assert_eq!(stage(), path);
    // A file system can take both names for one file.
    fs::rename(app.join("word.ts"), app.join("Word.ts")).unwrap();
    write("app.ts", "export { word } from './Word';\n");
    stage();
    // A folder takes the name of a file.
    write("lib", "");
    write("app.ts", "import './lib';\n");
    stage();
    fs::remove_file(app.join("lib")).unwrap();
    write("lib/index.ts", "export {};\n");
    stage();
}

/// Another caller's runner can answer for the same program, so no record stands in for it.
#[test]
#[cfg(unix)]
fn a_callers_runner_is_asked_for_each_version() {
    use std::os::unix::process::ExitStatusExt;
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.ts"), "export const a = 1;").unwrap();
    // A program that has not changed for long, as an installed tool.
    let tools = Tools {
        bundler: "/bin/sh".into(),
        checker: "/bin/sh".into(),
    };
    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &["a".into()],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Development {
            skip_typecheck: false,
        },
    };
    for version in ["1.0.0", "2.0.0"] {
        let built = build_with_output(&tools, &req, &|cmd| {
            let stdout = if cmd.get_args().any(|arg| arg == "--version") {
                version.into()
            } else {
                Vec::new()
            };
            if cmd.get_args().any(|arg| arg == "--bundle") {
                let stage = cmd.get_current_dir().unwrap();
                fs::write(stage.join(BUNDLE_FILENAME), "const a = 1;\nexport { a };\n")?;
                let map = r#"{"version":3,"sources":["app.ts"],"names":[],"mappings":"AAAA;AAAA"}"#;
                fs::write(stage.join(MAP), map)?;
                let meta = serde_json::json!({
                    "inputs": {"app.ts": {}},
                    "outputs": {
                        "app.bundle.mjs": {"imports": [], "exports": ["a"],
                            "inputs": {"app.ts": {"bytesInOutput": 12}}},
                        "app.bundle.mjs.map": {}
                    }
                });
                fs::write(stage.join("meta.json"), meta.to_string())?;
            }
            Ok(ProcessOutput {
                status: std::process::ExitStatus::from_raw(0),
                stdout,
                stderr: Vec::new(),
            })
        })
        .unwrap();
        let used = built.manifest.tools;
        assert_eq!(used.bundler.version, version);
        assert_eq!(used.checker.unwrap().version, version);
    }
}

#[test]
fn the_names_that_a_function_returns_are_told_only_when_its_text_has_them_all() {
    let names = |source| check::returned_names(source, "implementation").map(|n| n.join(" "));
    for told in [
        "export function implementation() { const b = 1; return { a() {}, b, 'c': 2 }; }",
        "export const implementation = () => ({ a: async () => 1, b: 2, c: 3 });",
        "export const implementation = context => { return { a: 1, b: 2, c: 3 }; };",
        "export const implementation = function () { return { a: 1, b: 2, c: 3 }; };",
    ] {
        assert_eq!(names(told).as_deref(), Some("a b c"), "{told}");
    }
    for untold in [
        "export function implementation() { return { a: 1, ...rest }; }",
        "export function implementation() { return { [name]: 1 }; }",
        "export function implementation() { const all = { a: 1 }; return all; }",
        "export function implementation() { if (old) return { a: 1 }; return { b: 1 }; }",
        "export { implementation } from './other.mjs';",
        "function implementation() { return { a: 1 }; }",
    ] {
        assert_eq!(names(untold), None, "{untold}");
    }
}
