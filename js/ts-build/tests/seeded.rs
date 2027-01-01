//! W1 seeded failures and W10 cost-law tests for `exact-js-ts-build`.
//!
//! Runs with zero external tool binaries so `cargo test -p exact-js-ts-build seeded_`
//! always verifies every admission, origin-attribution, refusal, and cost invariant.

use exact_js_admit::{admit_source, GrantedCapabilities, ModuleOrigin};
use exact_js_prelude::check_forbidden_globals;
use exact_js_ts_build::{
    admit_bundle_with_origins, build_with_output, build_with_public_env, define_args, factory_esm,
    AdmitCounts, BuildMode, BuildRequest, BundleManifest, Factory, PublicEnv, Tools, CHECKER_ENV,
    TOOLS_DIR_ENV,
};
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::process::ExitStatusExt;
#[cfg(windows)]
use std::os::windows::process::ExitStatusExt;
use std::{cell::RefCell, env, fs, path::Path, process::Command, process::Output, time::Instant};

fn simple_sourcemap(sources: &[&str], line_source_indices: &[Option<usize>]) -> String {
    let mut mappings = String::new();
    let mut prev_src: i64 = 0;
    for (idx, src_opt) in line_source_indices.iter().enumerate() {
        if idx > 0 {
            mappings.push(';');
        }
        if let Some(src_idx) = src_opt {
            // Segment: [gen_col=0, src_delta, orig_line_delta=0, orig_col_delta=0]
            let delta = (*src_idx as i64) - prev_src;
            prev_src = *src_idx as i64;
            mappings.push('A'); // gen_col 0
            mappings.push_str(&encode_vlq(delta));
            mappings.push('A'); // orig_line 0
            mappings.push('A'); // orig_col 0
        }
    }
    serde_json::json!({
        "version": 3,
        "sources": sources,
        "mappings": mappings
    })
    .to_string()
}

fn encode_vlq(value: i64) -> String {
    const B64: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut v = if value < 0 {
        ((-value) << 1) | 1
    } else {
        value << 1
    };
    let mut out = String::new();
    loop {
        let mut digit = (v & 31) as usize;
        v >>= 5;
        if v > 0 {
            digit |= 32;
        }
        out.push(B64[digit] as char);
        if v == 0 {
            break;
        }
    }
    out
}

#[test]
fn seeded_admission_bypass_is_refused() {
    let bad_bundle = "export function readHost() {\n  return window.location.href;\n}\n";
    let smap = simple_sourcemap(&["app.ts"], &[Some(0), Some(0), Some(0)]);

    // Real path refuses unguarded window.location in app-authored code.
    let err = admit_bundle_with_origins(
        bad_bundle,
        &smap,
        &["app.ts"],
        GrantedCapabilities::default(),
    )
    .expect_err("real admission must refuse unguarded window.location");
    assert_eq!(err.code(), "contract-ts-admission");
    assert!(err.to_string().contains("window"), "{err}");

    // Seeded mutation: bypassing admission lets unguarded window leak through,
    // which the acceptance predicate (`check_forbidden_globals`) refuses.
    let seeded_bypass_output = bad_bundle;
    assert!(
        check_forbidden_globals(seeded_bypass_output).is_err(),
        "acceptance check must refuse bypassed unguarded global"
    );
}

#[test]
fn seeded_unmapped_code_between_dependency_lines_stays_strict() {
    let bundle = "function before() { return 1 }\n\
                  export function readHost() { return window.location.href }\n\
                  function after() { return 2 }\n";
    let map = simple_sourcemap(&["node_modules/pkg/index.mjs"], &[Some(0), None, Some(0)]);
    let err = admit_bundle_with_origins(
        bundle,
        &map,
        &["node_modules/pkg/index.mjs"],
        Default::default(),
    )
    .unwrap_err();
    assert_eq!(err.code(), "contract-ts-admission");
    assert!(
        err.message.contains("`window` in app at bundle line 2"),
        "{err}"
    );
}

#[test]
fn seeded_generated_helper_diagnostic() {
    let helper =
        "var __export = (target, all) => {\n  for (var name in all) target.add(all[name]);\n};\n";
    let inputs = ["app.ts"];
    let admit = |source| {
        let map = simple_sourcemap(&inputs, &[source; 3]);
        admit_bundle_with_origins(helper, &map, &inputs, Default::default()).unwrap_err()
    };
    let err = admit(None);
    assert!(err.location.is_none());
    assert!(!err.message.contains("Map.get"), "{err}");
    assert!(
        err.message
            .contains("generated helper `__export` at bundle line 2"),
        "{err}"
    );
    let authored = admit(Some(0));
    assert!(
        authored.message.contains("in app at app.ts:1:1"),
        "{authored}"
    );
}

#[test]
fn seeded_crypto_binding_across_origins() {
    let inputs = ["node_modules/pkg/index.mjs", "app.ts"];
    let map = simple_sourcemap(&inputs, &[Some(0), Some(0), Some(1), None]);
    let admit = |src: &str| admit_bundle_with_origins(src, &map, &inputs, Default::default());
    let bundle = |dep: &str, arg: &str| {
        format!(
            "function read(crypto) {{ return crypto.value; }}\n{dep}\n\
         function run() {{ return read({arg}); }}\nexport {{ run }};\n"
        )
    };
    let data = bundle("var crypto = { value: 7 };", "crypto");
    assert_eq!(admit(&data).unwrap().0, data);
    let alias = data.replace("export { run }", "export { run, read as crypto }");
    assert_eq!(admit(&alias).unwrap().0, alias);

    let err = admit(&bundle("", "crypto")).unwrap_err();
    assert!(err.message.contains("`crypto` in app"), "{err}");
    let trapped = bundle("function id() { return crypto.randomUUID(); }", "{}");
    let (rewritten, _, _) = admit(&trapped).unwrap();
    assert!(rewritten.contains("may not read `crypto.randomUUID`"));
    let err = admit(&bundle("var id = crypto.randomUUID();", "{}")).unwrap_err();
    assert!(
        err.message.contains("`crypto.randomUUID` in package `pkg`"),
        "{err}"
    );
}

#[test]
fn seeded_malformed_source_map_refuses() {
    let valid = simple_sourcemap(&["app.ts"], &[Some(0)]);
    let line = "AA+/////HA"; // source line u32::MAX, zero-based
    let col = "AAAggggggI"; // source column 2^32, zero-based
    for bad in ["!", "g", "A,", "AA", "ACAA", "AAAA;;!", line, col] {
        let map = valid.replace("AAAA", bad);
        let err = admit_bundle_with_origins(
            "export const a = 1;\n",
            &map,
            &["app.ts"],
            Default::default(),
        )
        .expect_err("malformed mapping must refuse");
        assert_eq!(err.code(), "contract-ts-bundle", "{bad}");
    }
}

#[test]
fn seeded_intl_witnesses_are_references() {
    for (expression, expected) in [
        ("/Intl/.test(text)", false),
        ("Intl.DateTimeFormat().format(1)", true),
    ] {
        let code = format!("export function read(text) {{ return {expression}; }}\n");
        let map = simple_sourcemap(&["app.ts"], &[Some(0)]);
        let (_, uses_intl, _) =
            admit_bundle_with_origins(&code, &map, &["app.ts"], Default::default()).unwrap();
        assert_eq!(uses_intl, expected, "{expression}");
    }
}

#[test]
fn seeded_cross_origin_exports_preserve_only_resolved_browser_names() {
    let inputs = ["node_modules/local/_bridge.ts", "app.ts"];
    let map = simple_sourcemap(&inputs, &[Some(0), Some(0), Some(1), Some(1), None]);
    let admit = |src: &str| admit_bundle_with_origins(src, &map, &inputs, Default::default());
    for name in ["top", "window"] {
        let bundle = format!(
            "function pump() {{ return false; }}\n\
             function measure() {{ return 1; }}\n\
             async function height(n) {{ const {name} = Math.round(n); return {name} > 0 ? {name} : measure(); }}\n\
             function outside() {{ return 0; }}\n\
             export {{ pump as __exactLocalPump, height }};\n"
        );
        let (output, _, counts) = admit(&bundle).unwrap();
        assert_eq!(output, bundle);
        assert_eq!(counts.admit_segments, 2);

        let exported = bundle
            .replace(
                "function outside() { return 0; }",
                &format!("const {name} = 0;"),
            )
            .replace("height };", &format!("height, {name} as value }};"));
        assert_eq!(admit(&exported).unwrap().0, exported);

        let free = bundle.replace("return 0;", &format!("return {name};"));
        let err = admit(&free).unwrap_err();
        assert!(err.message.contains(&format!("`{name}` in app")), "{err}");
        assert!(err.message.contains("bundle line 4"), "{err}");
        let dep = bundle.replace("return 1;", &format!("return {name};"));
        let (rewritten, _, _) = admit(&dep).unwrap();
        assert!(rewritten.contains(&format!("may not read `{name}`")));
    }
}

#[test]
fn seeded_origin_attribution_separates_app_and_node_modules() {
    let bundle = concat!(
        "function depWidth() {\n",
        "  return window.innerWidth;\n",
        "}\n",
        "export function answer() {\n",
        "  return typeof window !== \"undefined\" ? 1 : 0;\n",
        "}\n",
    );
    let smap = simple_sourcemap(
        &["node_modules/pkg/index.mjs", "app.ts"],
        &[Some(0), Some(0), Some(0), Some(1), Some(1), Some(1)],
    );

    let (admitted, uses_intl, _counts) = admit_bundle_with_origins(
        bundle,
        &smap,
        &["node_modules/pkg/index.mjs", "app.ts"],
        GrantedCapabilities::default(),
    )
    .expect("node_modules in-function window rewrites to lazy trap");
    assert!(!uses_intl);
    assert!(admitted.contains("may not read `window`"));
    assert!(check_forbidden_globals(&admitted).is_ok());

    // Seeded mutation 1: top-level window in node_modules is still build-refused (LLP 1192 D3).
    let top_level_dep = "const w = window.location;\nexport function f() { return 1; }\n";
    let top_smap = simple_sourcemap(
        &["node_modules/pkg/index.mjs", "app.ts"],
        &[Some(0), Some(1)],
    );
    let err = admit_bundle_with_origins(
        top_level_dep,
        &top_smap,
        &["node_modules/pkg/index.mjs", "app.ts"],
        GrantedCapabilities::default(),
    )
    .expect_err("top-level window in node_modules must be refused");
    assert_eq!(err.code(), "contract-ts-admission");

    // Seeded mutation 2: misattributing dep lines as app-authored refuses the valid lazy trap.
    let wrong_smap = simple_sourcemap(
        &["app.ts"],
        &[Some(0), Some(0), Some(0), Some(0), Some(0), Some(0)],
    );
    let err2 = admit_bundle_with_origins(
        bundle,
        &wrong_smap,
        &["app.ts"],
        GrantedCapabilities::default(),
    )
    .expect_err("app-authored in-function window must be refused");
    assert_eq!(err2.code(), "contract-ts-admission");
}

#[test]
fn seeded_authored_strings_cannot_spoof_origin_or_intl() {
    // Authored string contains fake `// node_modules/...` marker and `"Intl.NumberFormat"`.
    // Origin MUST come from structured source map (never text search), and Intl scan must
    // ignore string literals and comments.
    let clean_bundle = concat!(
        "export function banner() {\n",
        "  // Intl.DateTimeFormat comment\n",
        "  const fake = \"// node_modules/fake/index.js\\nIntl.NumberFormat\";\n",
        "  return fake;\n",
        "}\n",
    );
    let smap = simple_sourcemap(&["app.ts"], &[Some(0); 5]);
    let (_admitted, uses_intl, _) = admit_bundle_with_origins(
        clean_bundle,
        &smap,
        &["app.ts"],
        GrantedCapabilities::default(),
    )
    .expect("clean authored strings must pass");
    assert!(
        !uses_intl,
        "string literal / comment mentioning Intl must not set uses_intl"
    );

    // Even if authored string says `// node_modules/pkg/index.js`, an unguarded `window`
    // after it in app.ts is still attributed to `app` and refused.
    let spoof_bundle = concat!(
        "export function spoof() {\n",
        "  const marker = \"// node_modules/pkg/index.js\";\n",
        "  return marker + window.location.href;\n",
        "}\n",
    );
    let smap2 = simple_sourcemap(&["app.ts"], &[Some(0); 4]);
    let err = admit_bundle_with_origins(
        spoof_bundle,
        &smap2,
        &["app.ts"],
        GrantedCapabilities::default(),
    )
    .expect_err("fake node_modules marker in string must not weaken app admission");
    assert_eq!(err.code(), "contract-ts-admission");

    // Real Intl identifier sets uses_intl = true.
    let intl_bundle =
        "export function fmt(n) {\n  return new Intl.NumberFormat(\"en-US\").format(n);\n}\n";
    let smap3 = simple_sourcemap(&["app.ts"], &[Some(0); 3]);
    let (_admitted, uses_intl, _) = admit_bundle_with_origins(
        intl_bundle,
        &smap3,
        &["app.ts"],
        GrantedCapabilities::default(),
    )
    .expect("real Intl call must pass");
    assert!(uses_intl, "real Intl reference must set uses_intl = true");
}

#[test]
fn seeded_checker_variable_names_a_program_on_path() {
    let driver = Path::new(env!("CARGO_BIN_EXE_exact-ts-build"));
    let dir = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let suffix = env::consts::EXE_SUFFIX;
    fs::create_dir(dir.path().join("bin")).unwrap();
    fs::write(dir.path().join(format!("bin/esbuild{suffix}")), b"").unwrap();
    // The driver stands in for a Bun without `check`: it fails and prints only to stderr.
    // Windows tools often report the suffix in capitals.
    let name = format!("Bun{}", suffix.to_uppercase());
    let programs = dir.path().join("programs");
    fs::create_dir(&programs).unwrap();
    fs::hard_link(driver, programs.join(&name)).unwrap();
    let app = dir.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("app.ts"), "export const x = 1;\n").unwrap();
    let request = dir.path().join("request.json");
    let json = serde_json::json!({
        "app_dir": app, "contract_dts": "", "sources": [], "dev": false, "skip_typecheck": false
    });
    fs::write(&request, json.to_string()).unwrap();

    let run = |checker: &str, bundler: &str| {
        let out = Command::new(driver)
            .env(TOOLS_DIR_ENV, dir.path())
            .env(CHECKER_ENV, checker)
            .env("EXACT_TS_BUNDLER", bundler)
            .env("PATH", &programs)
            .stdin(fs::File::open(&request).unwrap())
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let invalid = run(&name, "Bun");
    assert!(invalid.contains("Unknown TypeScript bundler"), "{invalid}");
    assert!(invalid.contains(TOOLS_DIR_ENV), "{invalid}");
    let found = run(&name, "");
    assert!(found.contains("Bun 1.4.5 or later"), "{found}");
    let missing = run("absent", "");
    assert!(
        missing.contains("no TypeScript checker at `absent`"),
        "{missing}"
    );
}

#[test]
fn seeded_request_from_a_newer_exact_is_refused() {
    let request = tempfile::NamedTempFile::new().unwrap();
    let json = r#"{"app_dir":"","contract_dts":"","sources":[],"dev":false,"skip_typecheck":false,"later":1}"#;
    fs::write(&request, json).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_exact-ts-build"))
        .stdin(fs::File::open(&request).unwrap())
        .output()
        .unwrap();
    assert!(!out.status.success());
    let why = String::from_utf8(out.stderr).unwrap();
    assert!(why.contains("unknown field `later`"), "{why}");
}

#[test]
fn seeded_request_with_another_package_declaration_is_refused() {
    use sha2::{Digest, Sha256};
    let vision = include_bytes!("../../../modules/registry/declarations/vision.json");
    let same = format!("{:x}", Sha256::digest(vision));
    let run = |id: &str, hash: &str| {
        let request = tempfile::NamedTempFile::new().unwrap();
        let json = serde_json::json!({
            "app_dir": "", "contract_dts": "", "sources": [], "dev": false,
            "skip_typecheck": false, "packages": { id: hash }
        });
        fs::write(&request, json.to_string()).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_exact-ts-build"))
            .stdin(fs::File::open(&request).unwrap())
            .output()
            .unwrap();
        String::from_utf8(out.stderr).unwrap()
    };
    let refused = |id: &str| format!("another declaration of {id}");
    assert!(run("@exact/vision", "0").contains(&refused("@exact/vision")));
    assert!(run("@exact/later", &same).contains(&refused("@exact/later")));
    let why = run("@exact/vision", &same);
    assert!(!why.contains("another declaration"), "{why}");
}

#[test]
fn seeded_tools_missing_refusal_names_tool_directory() {
    let dir = tempfile::tempdir().unwrap();
    let err = Tools::resolve_in(dir.path()).unwrap_err();
    assert_eq!(err.code(), "contract-ts-tools-missing");
    let msg = err.to_string();
    assert!(msg.contains(TOOLS_DIR_ENV), "{msg}");
    assert!(msg.contains("bin/esbuild"), "{msg}");
    assert!(!msg.contains("toolchain install"), "{msg}");

    // Seed with only bundler present (checker still missing) -> must still refuse.
    std::fs::create_dir_all(dir.path().join("bin")).unwrap();
    let bundler = dir
        .path()
        .join("bin/esbuild")
        .with_extension(std::env::consts::EXE_EXTENSION);
    std::fs::write(bundler, b"").unwrap();
    let err2 = Tools::resolve_in(dir.path()).unwrap_err();
    assert_eq!(err2.code(), "contract-ts-tools-missing");
    assert!(err2.to_string().contains("lib/tsc or bin/tsc"), "{err2}");
}

#[test]
fn seeded_a_tool_that_cannot_start_is_no_fault_of_the_app() {
    let dir = tempfile::tempdir().unwrap();
    let (app, directory) = (dir.path().join("app"), dir.path().join("tools"));
    let [bundler, checker] = ["bin/esbuild", "lib/tsc"].map(|name| {
        let tool = directory
            .join(name)
            .with_extension(env::consts::EXE_EXTENSION);
        fs::create_dir_all(tool.parent().unwrap()).unwrap();
        fs::write(tool, "no program").unwrap();
        Path::new(name).file_name().unwrap().to_str().unwrap()
    });
    fs::create_dir(&app).unwrap();
    fs::write(app.join("app.ts"), "export const f = () => 1;\n").unwrap();
    let tools = Tools::resolve_in(&directory).unwrap();
    let build = |skip_typecheck| {
        let req = BuildRequest {
            app_dir: &app,
            entry_file: "app.ts",
            contract_dts: "",
            expected_sources: &["f".into()],
            dep_root: None,
            grants: GrantedCapabilities::default(),
            mode: BuildMode::Development { skip_typecheck },
        };
        build_with_output(&tools, &req, &|command| command.output()).unwrap_err()
    };
    let account = factory_esm(
        &tools,
        Factory::Login,
        "app.ts",
        [("app.ts", &b"export {}"[..])],
        None,
    );
    for (error, tool) in [
        (build(false), checker),
        (build(true), bundler),
        (account.unwrap_err(), bundler),
    ] {
        assert_eq!(error.code(), "toolchain.execute", "{error}");
        assert!(error.message.starts_with("Cannot start "), "{error}");
        assert!(error.message.contains(tool), "{error}");
    }
}

fn assert_admit_cost_law(
    counts: AdmitCounts,
    bundle_bytes: usize,
    line_count: usize,
    origin_transitions: usize,
) -> Result<(), String> {
    if counts.sourcemap_lines > line_count {
        return Err(format!(
            "sourcemap_lines {} > line_count {}",
            counts.sourcemap_lines, line_count
        ));
    }
    if counts.admit_segments > origin_transitions {
        return Err(format!(
            "admit_segments {} > origin_transitions {}",
            counts.admit_segments, origin_transitions
        ));
    }
    if counts.admit_bytes > bundle_bytes {
        return Err(format!(
            "admit_bytes {} > bundle_bytes {}",
            counts.admit_bytes, bundle_bytes
        ));
    }
    if counts.prelude_bytes > bundle_bytes {
        return Err(format!(
            "prelude_bytes {} > bundle_bytes {}",
            counts.prelude_bytes, bundle_bytes
        ));
    }
    if counts.intl_bytes > bundle_bytes {
        return Err(format!(
            "intl_bytes {} > bundle_bytes {}",
            counts.intl_bytes, bundle_bytes
        ));
    }
    Ok(())
}

fn synth_two_origin_bundle(fn_count: usize) -> (String, String, usize) {
    let mut bundle = String::new();
    let mut line_origins = Vec::new();
    for i in 0..fn_count {
        bundle.push_str(&format!("function dep_{i}(x) {{ return x + {i}; }}\n"));
        line_origins.push(Some(0));
    }
    for i in 0..fn_count {
        bundle.push_str(&format!(
            "export function app_{i}(x) {{ return dep_{i}(x) * 2; }}\n"
        ));
        line_origins.push(Some(1));
    }
    let lines = line_origins.len();
    let smap = simple_sourcemap(&["node_modules/lib/index.mjs", "app.ts"], &line_origins);
    (bundle, smap, lines)
}

/// Seeded W10 excess-work implementation: runs `admit_source` once per line over the whole prefix.
fn seeded_excess_per_line_admit(bundle: &str) -> AdmitCounts {
    let mut counts = AdmitCounts::default();
    let mut prefix_len = 0usize;
    for line in bundle.lines() {
        prefix_len += line.len() + 1;
        let _ = admit_source(
            &bundle[..prefix_len.min(bundle.len())],
            ModuleOrigin::AppAuthored,
            GrantedCapabilities::default(),
        );
        counts.sourcemap_lines += 1;
        counts.admit_segments += 1;
        counts.admit_bytes += prefix_len.min(bundle.len());
    }
    counts
}

#[test]
fn seeded_w10_linear_admission_cost_law_and_excess_work_refused() {
    // Test at two sizes 16x apart (16 vs 256 functions per origin = 32 vs 512 lines).
    for n in [16usize, 256usize] {
        let (bundle, smap, lines) = synth_two_origin_bundle(n);
        let t0 = Instant::now();
        let (_out, _intl, counts) = admit_bundle_with_origins(
            &bundle,
            &smap,
            &["node_modules/lib/index.mjs", "app.ts"],
            GrantedCapabilities::default(),
        )
        .expect("synthetic bundle must admit");
        let elapsed_us = t0.elapsed().as_micros();
        eprintln!(
            "W10 admit N={n} lines={lines} bytes={} segments={} admit_bytes={} time_us={elapsed_us}",
            bundle.len(),
            counts.admit_segments,
            counts.admit_bytes
        );
        assert_admit_cost_law(counts, bundle.len(), lines, 2)
            .expect("real admission must satisfy linear W10 cost law");

        // Same check must refuse the seeded per-line quadratic rescan implementation.
        let excess = seeded_excess_per_line_admit(&bundle);
        assert!(
            assert_admit_cost_law(excess, bundle.len(), lines, 2).is_err(),
            "W10 check must refuse seeded excess-work implementation at N={n}"
        );
    }
}

#[test]
fn seeded_public_env_refuses_reserved_bare_process_and_invalid_keys() {
    let mut env = PublicEnv::new();
    for key in [
        "",
        "NODE_ENV",
        "process",
        "process.env",
        "A.B",
        "1BAD",
        "FOO=BAR",
        "FOO BAR",
        "A\"",
        "A'",
        "A\n",
        "A\t",
        "A\0",
        "$A",
        "Ä",
        &"A".repeat(129),
    ] {
        let err = env.insert(key, "value").unwrap_err();
        assert_eq!(err.code(), "contract-ts-public-env", "{key:?}");
    }
    assert_eq!(
        env.insert("PUBLIC", "x".repeat(4097)).unwrap_err().code(),
        "contract-ts-public-env"
    );
    assert_eq!(env.keys().count(), 0);
    let value = "x\"; alert(1)//\n";
    env.insert("PUBLIC", value).unwrap();
    let args = define_args(BuildMode::Release, &env);
    assert_eq!(
        args[1],
        r#"--define:process.env.PUBLIC="x\"; alert(1)//\n""#
    );
    let literal = args[1]
        .strip_prefix("--define:process.env.PUBLIC=")
        .unwrap();
    assert_eq!(serde_json::from_str::<String>(literal).unwrap(), value);
}

fn fixture_tools(dir: &Path) -> Tools {
    for name in ["bin/esbuild", "lib/tsc"] {
        let path = dir.join(name).with_extension(env::consts::EXE_EXTENSION);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, name.repeat(4097)).unwrap();
    }
    Tools::resolve_in(dir).unwrap()
}

#[test]
fn seeded_native_bundle_limit_precedes_dependency_admission() {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.ts"), "export function run() {}").unwrap();
    let tools = fixture_tools(app.path());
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
    let dep = "node_modules/@test/client/browser.js";
    let build = |raw: &str| {
        build_with_output(&tools, &req, &|cmd| {
            if cmd.get_args().any(|arg| arg == "--bundle") {
                let stage = cmd.get_current_dir().unwrap();
                fs::create_dir_all(stage.join("node_modules/@test/client"))?;
                for path in [dep, "a.js", "z.js"] {
                    fs::write(stage.join(path), "")?;
                }
                fs::write(stage.join("app.bundle.mjs"), raw)?;
                fs::write(
                    stage.join("app.bundle.mjs.map"),
                    simple_sourcemap(&[dep], &[Some(0)]),
                )?;
                let meta = serde_json::json!({
                    "inputs": {"app.ts": {}, (dep): {}, "a.js": {}, "z.js": {}},
                    "outputs": {
                        "app.bundle.mjs": {"imports": [], "exports": ["run"], "inputs": {
                            "app.ts": {"bytesInOutput": 1},
                            "z.js": {"bytesInOutput": 20},
                            "a.js": {"bytesInOutput": 20},
                            (dep): {"bytesInOutput": raw.len() - 41}
                        }},
                        "app.bundle.mjs.map": {}
                    }
                });
                fs::write(stage.join("meta.json"), meta.to_string())?;
            }
            Ok(Output {
                status: std::process::ExitStatus::from_raw(0),
                stdout: b"1.0.0\n".to_vec(),
                stderr: Vec::new(),
            })
        })
    };
    let limit = exact_js_ibex_compile::max_bundle_source_bytes();
    let probe = "const ua = navigator.userAgent.toLowerCase().trim();";
    let large = format!(
        "{probe}\nfunction run() {{ return ua; }}\nexport {{ run }};\n/*{}*/",
        "x".repeat(limit)
    );
    let err = build(&large).unwrap_err();
    assert_eq!(err.code(), "contract-ts-bytecode", "{err}");
    assert!(
        err.message.contains(&format!("{} bytes", large.len())),
        "{err}"
    );
    assert!(
        err.message
            .contains(&format!("max_source_bytes limit of {limit} bytes")),
        "{err}"
    );
    assert!(
        err.message.contains(&format!(
            "{dep} ({} bytes), a.js (20 bytes), z.js (20 bytes)",
            large.len() - 41
        )),
        "{err}"
    );
    assert!(!err.message.contains("app.ts (1 byte") && !err.message.contains("navigator"));

    let err = build(probe).unwrap_err();
    assert_eq!(err.code(), "contract-ts-admission");
    assert!(
        err.message
            .contains("`navigator` in package `@test/client`"),
        "{err}"
    );
    assert_eq!(err.location.unwrap().file, Path::new(dep));

    let source = |body: &str| {
        let code = format!("function run() {{ {body} }}\nexport {{ run }};\n");
        let padding = "x".repeat(limit - code.len() - 4);
        format!("{code}/*{padding}*/")
    };
    let raw = source("return 1;");
    let exact = build(&raw.replace("{ run }", "{\n  run\n}")).unwrap();
    assert_eq!(exact.bundle_mjs.len(), limit);
    let err = build(&(raw + "\n")).unwrap_err();
    assert_eq!(err.code(), "contract-ts-bytecode", "{err}");
    let err = build(&source("return navigator;")).unwrap_err();
    assert_eq!(err.code(), "contract-ts-bytecode", "{err}");
    assert!(err.message.contains(dep), "{err}");
}

/// The stand-in bundler reports each output that a build must refuse. The first case builds, so
/// a refusal comes from the output it names.
#[test]
fn seeded_bundler_output_must_match_the_contract() {
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.ts"), "export function run() {}").unwrap();
    let tools = fixture_tools(app.path());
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
    let build = |failed: bool, exports: &[&str], imports: &[&str], extra: &str| {
        build_with_output(&tools, &req, &|cmd| {
            let bundling = cmd.get_args().any(|arg| arg == "--bundle");
            if bundling {
                let stage = cmd.get_current_dir().unwrap();
                let code = "function run() { return 1; }\nexport { run };\n";
                fs::write(stage.join("app.bundle.mjs"), code)?;
                let map = simple_sourcemap(&["app.ts"], &[Some(0), Some(0)]);
                fs::write(stage.join("app.bundle.mjs.map"), map)?;
                let imports: Vec<_> = imports
                    .iter()
                    .map(|path| serde_json::json!({"path": path, "external": true}))
                    .collect();
                let mut meta = serde_json::json!({
                    "inputs": {"app.ts": {}},
                    "outputs": {
                        "app.bundle.mjs": {"imports": imports, "exports": exports,
                            "inputs": {"app.ts": {"bytesInOutput": 28}}},
                        "app.bundle.mjs.map": {}
                    }
                });
                if !extra.is_empty() {
                    meta["outputs"][extra] = serde_json::json!({});
                }
                fs::write(stage.join("meta.json"), meta.to_string())?;
            }
            Ok(Output {
                status: std::process::ExitStatus::from_raw(if bundling && failed { 1 } else { 0 }),
                stdout: b"1.0.0\n".to_vec(),
                stderr: b"Could not resolve \"exact:fs\"".to_vec(),
            })
        })
    };
    assert_eq!(
        build(false, &["run"], &[], "").unwrap().manifest.exports,
        ["run"]
    );
    for (refusal, code, text) in [
        (
            build(false, &[], &[], ""),
            "contract-ts-exports",
            "missing required export(s): run",
        ),
        (
            build(false, &["run", "helper"], &[], ""),
            "contract-ts-exports",
            "exports undeclared export(s): helper",
        ),
        (
            build(false, &["run"], &[], "app.bundle.css"),
            "contract-ts-bundle",
            "app.bundle.css",
        ),
        (
            build(false, &["run"], &["exact:fs"], ""),
            "contract-ts-bundle",
            "forbidden external/dynamic imports: [\"exact:fs\"]",
        ),
        (
            build(true, &["run"], &[], ""),
            "contract-ts-bundle",
            "Could not resolve \"exact:fs\"",
        ),
    ] {
        let err = refusal.expect_err(text);
        assert_eq!(err.code(), code, "{err}");
        assert!(err.message.contains(text), "{err}");
    }
}

#[test]
fn seeded_sqlite_grant_stops_native_and_standalone_builds() {
    let source = r#"export const grants = "sqlite.open app:/data/probe.db";
export function probe() { return "ready"; }"#;
    let app = tempfile::tempdir().unwrap();
    fs::write(app.path().join("app.ts"), source).unwrap();
    let tool_dir = tempfile::tempdir().unwrap();
    let tools = fixture_tools(tool_dir.path());
    let request = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "",
        expected_sources: &["probe".into()],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    // The grants are named first, even where no tool can start.
    let error = build_with_output(&tools, &request, &|_| {
        Err(std::io::ErrorKind::NotFound.into())
    })
    .unwrap_err();
    assert_eq!(error.code(), "contract-ts-grants");
    assert!(error.message.contains("sqlite.open"));
    let standalone = exact_js_ibex_compile::compile_app_entry(source).unwrap_err();
    assert!(
        standalone
            .to_string()
            .contains(error.message.lines().next().unwrap()),
        "{standalone}"
    );
}

#[test]
fn seeded_build_passes_define_args_and_preserves_typeof_process_undefined() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.ts"),
        "export function mode() { return process.env.NODE_ENV; }",
    )
    .unwrap();
    let tool_dir = tempfile::tempdir().unwrap();
    let tools = fixture_tools(tool_dir.path());
    let calls = RefCell::new(Vec::new());
    let runner = |command: &mut std::process::Command| {
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_str().unwrap().to_owned())
            .collect();
        if args.iter().any(|arg| arg == "--bundle") {
            calls.borrow_mut().push(args.clone());
            let stage = command.get_current_dir().unwrap();
            fs::write(
                stage.join("app.bundle.mjs"),
                "function mode() { return typeof process === \"undefined\"; }\nexport { mode };\n",
            )?;
            fs::write(
                stage.join("app.bundle.mjs.map"),
                simple_sourcemap(&["app.ts"], &[Some(0), Some(0)]),
            )?;
            fs::write(
                stage.join("meta.json"),
                serde_json::json!({
                    "inputs": {"app.ts": {}},
                    "outputs": {
                        "app.bundle.mjs": {"imports": [], "exports": ["mode"],
                            "inputs": {"app.ts": {"bytesInOutput": 40}}},
                        "app.bundle.mjs.map": {}
                    }
                })
                .to_string(),
            )?;
        }
        Ok(Output {
            status: std::process::ExitStatus::from_raw(0),
            stdout: if args == ["--version"] {
                b"1.0.0\n".to_vec()
            } else {
                Vec::new()
            },
            stderr: Vec::new(),
        })
    };
    let mut req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "export interface TypeScriptSources { mode(): string }",
        expected_sources: &["mode".into()],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Release,
    };
    let env = PublicEnv::try_from_pairs([("PUBLIC_API_URL", "https://api.example")]).unwrap();
    let built = build_with_public_env(&tools, &req, &env, &runner).unwrap();
    assert_eq!(built.manifest.defined_env, ["NODE_ENV", "PUBLIC_API_URL"]);
    assert!(!built.manifest_json.contains("https://api.example"));
    assert!(built
        .bundle_mjs
        .contains("typeof process === \"undefined\""));
    let parsed: BundleManifest = serde_json::from_str(&built.manifest_json).unwrap();
    assert_eq!(parsed, built.manifest);
    let digest = |name: &str| format!("{:x}", Sha256::digest(name.repeat(4097)));
    assert_eq!(parsed.tools.bundler.sha256, digest("bin/esbuild"));
    assert_eq!(parsed.tools.checker.unwrap().sha256, digest("lib/tsc"));
    let mut legacy: serde_json::Value = serde_json::from_str(&built.manifest_json).unwrap();
    legacy.as_object_mut().unwrap().remove("defined_env");
    let legacy: BundleManifest = serde_json::from_value(legacy).unwrap();
    assert!(legacy.defined_env.is_empty());
    assert!(serde_json::to_value(&legacy)
        .unwrap()
        .get("defined_env")
        .is_none());

    for mode in [
        BuildMode::Release,
        BuildMode::Development {
            skip_typecheck: false,
        },
        BuildMode::Development {
            skip_typecheck: true,
        },
    ] {
        req.mode = mode;
        let built = build_with_output(&tools, &req, &runner).unwrap();
        assert_eq!(built.manifest.defined_env, ["NODE_ENV"]);
    }
    let calls = calls.into_inner();
    assert_eq!(calls.len(), 4);
    let production = r#"--define:process.env.NODE_ENV="production""#;
    let development = r#"--define:process.env.NODE_ENV="development""#;
    let public_url = r#"--define:process.env.PUBLIC_API_URL="https://api.example""#;
    for (args, expected) in calls.iter().zip([
        vec![production, public_url],
        vec![production],
        vec![development],
        vec![development],
    ]) {
        assert!(args.iter().any(|arg| arg == "--sources-content=false"));
        assert_eq!(
            args.iter()
                .filter(|arg| arg.starts_with("--define:"))
                .map(String::as_str)
                .collect::<Vec<_>>(),
            expected
        );
        assert!(args.iter().all(|arg| !arg.starts_with("--define:process=")
            && !arg.starts_with("--define:process.env=")));
    }
}

#[test]
fn seeded_post_tree_shake_env_branch_admitted_while_bare_process_refused() {
    let map = simple_sourcemap(&["app.ts"], &[Some(0)]);
    for code in [
        "export function mode() { return \"production\"; }",
        "export function probe() { return typeof process === \"undefined\"; }",
        "export function probe() { return typeof process !== \"undefined\"; }",
    ] {
        let (admitted, _, _) =
            admit_bundle_with_origins(code, &map, &["app.ts"], Default::default()).unwrap();
        assert_eq!(admitted, code);
    }
    for expr in [
        "process.exit(1)",
        "process.env.SECRET",
        "process.env.NODE_ENV",
    ] {
        let code = format!("export function mode() {{ return {expr}; }}");
        let err =
            admit_bundle_with_origins(&code, &map, &["app.ts"], Default::default()).unwrap_err();
        assert_eq!(err.code(), "contract-ts-admission");
        assert!(err.message.contains("process"), "{err}");
    }
}

#[test]
fn seeded_build_ignores_unreferenced_assets_and_unimported_broken_sources() {
    let app = tempfile::tempdir().unwrap();
    fs::write(
        app.path().join("app.ts"),
        "export function count(text: string) { return text.length; }\n",
    )
    .unwrap();
    fs::create_dir_all(app.path().join("archive")).unwrap();
    fs::write(
        app.path().join("archive/recording.bin"),
        vec![0u8; 16 * 1024 * 1024],
    )
    .unwrap();
    fs::write(
        app.path().join("archive/unfinished.ts"),
        "export const unfinished =\n//# sourceMappingURL=unused.map\n",
    )
    .unwrap();

    let tool_dir = tempfile::tempdir().unwrap();
    let tools = fixture_tools(tool_dir.path());
    let seen_archive = RefCell::new(false);
    let runner = |command: &mut std::process::Command| {
        let args: Vec<_> = command
            .get_args()
            .map(|arg| arg.to_str().unwrap().to_owned())
            .collect();
        if args.iter().any(|arg| arg == "--bundle") {
            let stage = command.get_current_dir().unwrap();
            if stage.join("archive/recording.bin").exists()
                || stage.join("archive/unfinished.ts").exists()
            {
                *seen_archive.borrow_mut() = true;
            }
            fs::write(
                stage.join("app.bundle.mjs"),
                "function count(text) { return text.length; }\nexport { count };\n",
            )?;
            fs::write(
                stage.join("app.bundle.mjs.map"),
                simple_sourcemap(&["app.ts"], &[Some(0), Some(0)]),
            )?;
            fs::write(
                stage.join("meta.json"),
                serde_json::json!({
                    "inputs": {"app.ts": {}},
                    "outputs": {
                        "app.bundle.mjs": {"imports": [], "exports": ["count"],
                            "inputs": {"app.ts": {"bytesInOutput": 32}}},
                        "app.bundle.mjs.map": {}
                    }
                })
                .to_string(),
            )?;
        }
        Ok(Output {
            status: std::process::ExitStatus::from_raw(0),
            stdout: if args == ["--version"] {
                b"1.0.0\n".to_vec()
            } else {
                Vec::new()
            },
            stderr: Vec::new(),
        })
    };

    let req = BuildRequest {
        app_dir: app.path(),
        entry_file: "app.ts",
        contract_dts: "export interface TypeScriptSources { count(text: string): number }",
        expected_sources: &["count".into()],
        dep_root: None,
        grants: Default::default(),
        mode: BuildMode::Development {
            skip_typecheck: true,
        },
    };
    let built = build_with_output(&tools, &req, &runner)
        .expect("development build must succeed beside unreferenced assets and unfinished files");
    assert_eq!(built.manifest.exports, ["count"]);
    assert!(
        !*seen_archive.borrow(),
        "unreferenced archive files must not be copied into the build snapshot"
    );

    // Seed: importing the broken file with `//# sourceMappingURL=` must still refuse.
    fs::write(
        app.path().join("app.ts"),
        "import { unfinished } from './archive/unfinished';\nexport function count(text: string) { return text.length + unfinished; }\n",
    )
    .unwrap();
    let err = build_with_output(&tools, &req, &runner)
        .expect_err("importing broken source with sourceMappingURL must fail staging");
    assert_eq!(err.code(), "contract-ts-bundle");
    assert!(
        err.message
            .contains("cannot identify source map comments in invalid module syntax"),
        "{err}"
    );
}

#[test]
fn seeded_closed_helper_inputs_across_origins() {
    let inputs = ["node_modules/pkg/index.mjs", "app.ts"];
    let map = simple_sourcemap(&inputs, &[None, None, None, Some(0), Some(1)]);
    let admit = |s: &str| admit_bundle_with_origins(s, &map, &inputs, Default::default());
    let source = "var keys = Object.getOwnPropertyNames;\n\
        var load = (fn, res) => () => fn && (res = (0, fn[keys(fn)[0]])(fn = 0));\n\
        var bind = (t, a) => { for (var k in a) put(t, k, { get: a[k] }) };\n\
        bind(out, { a: () => 1 }); load({ 'pkg.js'() {} });\n\
        bind(app, { b: () => 2 });\n";
    assert_eq!(admit(source).unwrap().0, source);
    for (from, to) in [
        ("a[k]", "a[input]"),
        ("put(t", "k = input, put(t"),
        ("a[k]", "a[k]()"),
        ("var keys", "Object = other; var keys"),
        ("var keys", "var Object = other, keys"),
        ("for (", "mutate(a); for ("),
        ("for (", "a = other; for ("),
        ("in a", "in other"),
        ("a: ()", "[key]: ()"),
        ("a: ()", "...other, a: ()"),
        ("a: ()", "__proto__: other, a: ()"),
        ("bind(app", "alias(bind); bind(app"),
        ("bind(app", "bind(...args); bind(app"),
        ("b: ()", "require: ()"),
        ("keys(fn)", "keys(other)"),
        ("[0]", "[input]"),
        ("Object.getOwnPropertyNames", "other"),
        ("fn = 0", "fn = other"),
        ("load({", "keys = fake; load({"),
        ("'pkg.js'", "'constructor'"),
    ] {
        let changed = source.replace(from, to);
        assert!(admit(&changed).is_err(), "{changed}");
    }
    let err = admit(&source.replace("a: ()", "[input]: ()")).unwrap_err();
    assert!(
        err.message
            .contains("generated helper `bind` at bundle line 3"),
        "{err}"
    );
    assert!(
        err.message.contains("node_modules/pkg/index.mjs:1:1"),
        "{err}"
    );
    assert_eq!(err.location.unwrap().line, 1);
}

#[test]
fn seeded_method_keys_and_browser_bindings_cross_origins() {
    let inputs = ["node_modules/pkg/index.mjs", "app.ts"];
    let map = simple_sourcemap(&inputs, &[Some(1), Some(0), Some(1), Some(0)]);
    let admit = |s: &str| admit_bundle_with_origins(s, &map, &inputs, Default::default());
    let source = "const window = 1;\nconst x = {\nget process() { return window }, with() {}\n};";
    assert_eq!(admit(source).unwrap().0, source);
    let err = admit(&source.replace("const window = 1;", "{ const window = 1; }")).unwrap_err();
    assert!(err.message.contains("`window` in app"), "{err}");
}

#[test]
fn seeded_view_name_comparison_confines_the_constructor() {
    let source = r#"function isBytes(a) { return a instanceof Uint8Array || ArrayBuffer.isView(a) && a.constructor.name === "Uint8Array" }"#;
    for origin in [ModuleOrigin::AppAuthored, ModuleOrigin::NodeModules] {
        let admit = |s: &str| admit_source(s, origin, Default::default());
        assert!(admit(source).passed());
        for changed in [
            "a.constructor",
            "a.constructor()",
            "a.constructor.name",
            "a.constructor.name() === 'Uint8Array'",
            "a.constructor.constructor('return 1')()",
            "a.constructor.name === input",
            "b.constructor.name === 'Uint8Array'",
            "a.constructor.name === 'Uint8Array' && a.constructor",
        ] {
            let code = source.replace("a.constructor.name === \"Uint8Array\"", changed);
            assert!(!admit(&code).passed_after_trap_rewrite(), "{code}");
        }
        assert!(!admit(&source.replace("isView", "other")).passed());
    }
}

#[test]
fn seeded_crypto_probe_keeps_the_grant_at_the_call() {
    let probe =
        r#"typeof globalThis == "object" && "crypto" in globalThis ? globalThis.crypto : void 0"#;
    let lazy = format!(r#"var c, init = __esm({{ "pkg.js"() {{ c = {probe}; }} }});"#);
    for probe in [&format!("var c = {probe};"), &lazy] {
        let check = |tail: &str, grant| {
            let src = format!("{probe} function f() {{ {tail} }}");
            admit_source(
                &src,
                ModuleOrigin::AppAuthored,
                GrantedCapabilities {
                    crypto_random: grant,
                    ..Default::default()
                },
            )
        };
        assert!(check("return c && typeof c.getRandomValues === 'function'", false).passed());
        let call = "return c.getRandomValues(new Uint8Array(1))";
        assert_eq!(
            check(call, false).findings[0].symbol,
            "crypto.getRandomValues"
        );
        assert_eq!(check(call, true).bridged_e14.len(), 1);
        for escape in [
            "return c",
            "return c.getRandomValues",
            "c = other",
            "return c[method]()",
        ] {
            assert!(!check(escape, true).passed(), "{escape}");
        }
    }
    for changed in [
        lazy.replace("var c,", "var c = other,"),
        lazy.replace("c =", "var c ="),
        lazy.replace("c =", "return c ="),
        lazy.replace("c =", "c ||="),
        lazy.replace("__esm", "other"),
        lazy.replace("var c,", "var c; var c,"),
        lazy.replace("\"crypto\" in globalThis", "true"),
    ] {
        assert!(
            !admit_source(&changed, ModuleOrigin::AppAuthored, Default::default()).passed(),
            "{changed}"
        );
    }
}
