//! Regression tests for issue #3643: unanswered package implementations and declared sources.

use super::TempDir;
use std::process::Command;

/// Issue #3643: an authored test that asks a source verify leaves unanswered
/// (a package name whose web implementation answers under the agent, or a
/// declared source's request) does not own its data, so a false expectation is
/// a `NOTE` naming the source rather than a `FAIL`. Installing `answer source`
/// gives the test ownership of its data again.
#[test]
fn verify_treats_unanswered_package_implementation_and_declared_sources_as_notes() {
    let run_entry = |entry: &std::path::Path,
                     target_dir: &std::path::Path,
                     trust: Option<&str>,
                     app_dir: Option<&std::path::Path>,
                     no_bun: bool,
                     extra_env: &[(&str, &str)]| {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_difftest"));
        cmd.arg("verify")
            .arg(entry)
            .args(["--runner-only", "--walks", "0"])
            .env("CARGO_TARGET_DIR", target_dir)
            .env_remove("EXACT_APP_DIR")
            .env_remove("EXACT_UPDATE_TRUST")
            .env_remove("EXACT_BACKEND_ORIGIN")
            .env_remove("EXACT_BACKEND_PROVENANCE")
            .env_remove("EXACT_VARIANT")
            .env_remove("EXACT_VARIANT_APP")
            .env_remove("API_ORIGIN");
        for (k, v) in extra_env {
            cmd.env(k, v);
        }
        if let Some(app) = app_dir {
            cmd.env("EXACT_APP_DIR", app);
        }
        if let Some(mode) = trust {
            cmd.env("EXACT_UPDATE_TRUST", mode);
        }
        if no_bun {
            cmd.env("BUN", "/nonexistent/bun").env("PATH", "");
        }
        let out = cmd.output().unwrap();
        (
            out.status.code(),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let run = |dir: &TempDir| {
        run_entry(
            &dir.join("app.contract"),
            &dir.join("target"),
            None,
            None,
            false,
            &[],
        )
    };
    let write_pkg = |dir: &std::path::Path, name: &str, exact: &str, web: Option<(&str, &str)>| {
        let pkg = dir.join("node_modules").join(name);
        std::fs::create_dir_all(&pkg).unwrap();
        std::fs::write(
            dir.join("package.json"),
            format!(r#"{{"name":"demo","private":true,"dependencies":{{"{name}":"1.0.0"}}}}"#),
        )
        .unwrap();
        let exports = if web.is_some() {
            r#"{".":"./exact.json","./web":"./web/exact.json"}"#
        } else {
            r#"{".":"./exact.json"}"#
        };
        std::fs::write(
            pkg.join("package.json"),
            format!(r#"{{"name":"{name}","version":"1.0.0","exports":{exports}}}"#),
        )
        .unwrap();
        std::fs::write(pkg.join("exact.json"), exact).unwrap();
        if let Some((web_exact, web_js)) = web {
            std::fs::create_dir_all(pkg.join("web")).unwrap();
            std::fs::write(pkg.join("web/exact.json"), web_exact).unwrap();
            std::fs::write(pkg.join("web/index.js"), web_js).unwrap();
        }
    };
    let assert_note =
        |(code, stdout, stderr): (Option<i32>, String, String), src: &str, ctx: &str| {
            assert_eq!(code, Some(0), "{ctx}:\n{stdout}\n{stderr}");
            let note = stdout
                .lines()
                .find(|l| l.starts_with("NOTE "))
                .unwrap_or_else(|| panic!("{ctx}: expected NOTE line:\n{stdout}"));
            assert!(
                note.contains(src)
                    && note.contains(&format!("answer source {src} with {{…}}"))
                    && !note.contains("with the oracle's data"),
                "{ctx}: unexpected NOTE:\n{note}"
            );
            assert!(
                !stdout.contains("FAIL ") && !stdout.contains("REFUSED "),
                "{ctx}: unexpected FAIL/REFUSED:\n{stdout}"
            );
        };
    let assert_fail =
        |(code, stdout, stderr): (Option<i32>, String, String), expect: &str, ctx: &str| {
            assert_eq!(code, Some(1), "{ctx}:\n{stdout}\n{stderr}");
            assert!(
                stdout.contains("FAIL ")
                    && (expect.is_empty() || stdout.contains(expect))
                    && !stdout.contains("NOTE ")
                    && !stdout.contains("REFUSED "),
                "{ctx}: unexpected output:\n{stdout}"
            );
        };
    let assert_refused =
        |(code, stdout, stderr): (Option<i32>, String, String), expect: &str, ctx: &str| {
            assert_eq!(code, Some(1), "{ctx}:\n{stdout}\n{stderr}");
            assert!(
                stdout.contains("REFUSED ")
                    && (expect.is_empty() || stdout.contains(expect))
                    && !stdout.contains("NOTE ")
                    && !stdout.contains("FAIL "),
                "{ctx}: unexpected output:\n{stdout}"
            );
        };

    let feed_web = (
        r#"{"kind":"implementation","implements":"@demo/feed@^1.0","platform":"web","targets":["web"],"sources":{"javascript":["index.js"]}}"#,
        "export function implementation() { return { greeting() { return { loading: false, text: 'hello' }; } }; }\n",
    );
    let feed_iface = r#"{
  "kind": "interface",
  "name": "@demo/feed",
  "version": "1.0.0",
  "grants": [],
  "substitute": "implementation",
  "shapes": { "Greeting": { "loading": "bool", "text": "string" } },
  "names": [{ "source": "greeting", "live": true, "answers": "Greeting" }]
}"#;
    let feed_net_iface = r#"{"kind":"interface","name":"@demo/feed","version":"1.0.0","grants":["net.fetch"],"substitute":"implementation","shapes":{"Greeting":{"loading":"bool","text":"string"}},"names":[{"source":"greeting","live":true,"grants":["net.fetch"],"answers":"Greeting"}]}"#;
    let pkg_app = "use Greeting, greeting from \"@demo/feed\"\n\ncomponent App\n  resource feed = greeting() as shape Greeting else empty(loading=true, text=\"\")\n  view\n    column\n      if feed.loading\n        text \"Loading\" testId=\"loading\"\n      else\n        text feed.text testId=\"greeting\"\n";
    let pkg_test = "test \"The greeting comes from the package\"\n  clock data\n  expect text \"greeting\" == \"hello\"\n";

    // (1) & (2) Issue #3643's exact package app and test, including from a nested
    // entry (`frames/example.contract`) and in a dot-named app directory.
    let pkg_dir = TempDir::new("3643-demo.app");
    write_pkg(&pkg_dir, "@demo/feed", feed_iface, Some(feed_web));
    std::fs::write(pkg_dir.join("app.contract"), pkg_app).unwrap();
    std::fs::write(pkg_dir.join("app.test.contract"), pkg_test).unwrap();
    assert_note(run(&pkg_dir), "greeting", "pkg unscripted");

    std::fs::create_dir_all(pkg_dir.join("frames")).unwrap();
    std::fs::write(pkg_dir.join("frames/example.contract"), pkg_app).unwrap();
    std::fs::write(pkg_dir.join("frames/example.test.contract"), pkg_test).unwrap();
    assert_note(
        run_entry(
            &pkg_dir.join("frames/example.contract"),
            &pkg_dir.join("target"),
            None,
            None,
            false,
            &[],
        ),
        "greeting",
        "nested entry frames/example.contract",
    );

    std::fs::write(
        pkg_dir.join("app.test.contract"),
        "test \"The greeting comes from the package\"\n  answer source greeting with {\"loading\": false, \"text\": \"hello\"}\n  clock data\n  expect text \"greeting\" == \"hello\"\n",
    )
    .unwrap();
    let (code, stdout, stderr) = run(&pkg_dir);
    assert_eq!(code, Some(0), "pkg answered ok:\n{stdout}\n{stderr}");
    assert!(
        !stdout.contains("NOTE ") && !stdout.contains("FAIL "),
        "{stdout}"
    );

    std::fs::write(
        pkg_dir.join("app.test.contract"),
        "test \"The greeting comes from the package\"\n  answer source greeting with {\"loading\": false, \"text\": \"bye\"}\n  clock data\n  expect text \"greeting\" == \"hello\"\n",
    )
    .unwrap();
    assert_fail(run(&pkg_dir), "", "pkg answered wrong");

    // (3) Declared source: unscripted (without needing Bun), answered ok, answered wrong.
    let fetch_dir = TempDir::new("3643-declared");
    std::fs::write(
        fetch_dir.join("app.contract"),
        "shape Greeting\n  loading: bool\n  text: string\n\nsource greeting() as shape Greeting\n  url \"https://example.com/greeting\"\n\ncomponent App\n  resource feed = greeting() as shape Greeting else empty(loading=true, text=\"\")\n  view\n    column\n      if feed.loading\n        text \"Loading\" testId=\"loading\"\n      else\n        text feed.text testId=\"greeting\"\n",
    )
    .unwrap();
    std::fs::write(fetch_dir.join("app.test.contract"), pkg_test).unwrap();
    assert_note(
        run_entry(
            &fetch_dir.join("app.contract"),
            &fetch_dir.join("target"),
            None,
            None,
            true,
            &[],
        ),
        "greeting",
        "declared unscripted without Bun",
    );

    std::fs::write(
        fetch_dir.join("app.test.contract"),
        "test \"The greeting comes from the package\"\n  answer source greeting with {\"loading\": false, \"text\": \"hello\"}\n  clock data\n  expect text \"greeting\" == \"hello\"\n",
    )
    .unwrap();
    let (code, stdout, stderr) = run(&fetch_dir);
    assert_eq!(code, Some(0), "declared answered ok:\n{stdout}\n{stderr}");
    assert!(
        !stdout.contains("NOTE ") && !stdout.contains("FAIL "),
        "{stdout}"
    );

    std::fs::write(
        fetch_dir.join("app.test.contract"),
        "test \"The greeting comes from the package\"\n  answer source greeting with {\"loading\": false, \"text\": \"bye\"}\n  clock data\n  expect text \"greeting\" == \"hello\"\n",
    )
    .unwrap();
    assert_fail(run(&fetch_dir), "", "declared answered wrong");

    // (4) Declared-default substitute and ordinary native admission stay runner-owned (`FAIL`).
    let sub_dir = TempDir::new("3643-declared-substitute");
    write_pkg(
        &sub_dir,
        "@demo/defaults",
        r#"{"kind":"interface","name":"@demo/defaults","version":"1.0.0","grants":[],"shapes":{"Greeting":{"loading":"bool","text":"string"}},"names":[{"source":"greeting","live":true,"answers":"Greeting","substitute":{"default":{"loading":false,"text":"default"}}}]}"#,
        None,
    );
    std::fs::write(
        sub_dir.join("app.contract"),
        pkg_app.replace("@demo/feed", "@demo/defaults"),
    )
    .unwrap();
    std::fs::write(sub_dir.join("app.test.contract"), pkg_test).unwrap();
    assert_fail(run(&sub_dir), "(got \"default\")", "declared substitute");

    let page_dir = TempDir::new("3643-omitted-page");
    write_pkg(
        &page_dir,
        "@demo/page",
        r#"{"kind":"interface","name":"@demo/page","version":"1.0.0","grants":["auth.passkey"],"shapes":{"Greeting":{"loading":"bool","text":"string"}},"names":[{"source":"greeting","live":true,"options":{"rpId":"option<string>"},"grants":{"rpId":{"line":"auth.passkey","matches":"target","omitted":"page","refuse":"SecurityError"}},"answers":"Greeting","substitute":{"default":{"loading":false,"text":"hello"}}}]}"#,
        None,
    );
    std::fs::write(
        page_dir.join("app.contract"),
        pkg_app.replace("@demo/feed", "@demo/page"),
    )
    .unwrap();
    std::fs::write(page_dir.join("app.test.contract"), pkg_test).unwrap();
    assert_fail(run(&page_dir), "", "omitted page grant on native");

    // (5) Soundness #1: own-substitute interface with no web provider (`@demo/text-detection`
    // shipping Apple only) owns its declared web default (`FAIL`); explicit `app.json` binding
    // (never stale `.shells/app.json`) turns it into `NOTE`.
    let no_web_dir = TempDir::new("3643-no-web-impl");
    let td_pkg = no_web_dir.join("node_modules/@demo/text-detection");
    std::fs::create_dir_all(td_pkg.join("apple")).unwrap();
    std::fs::write(
        no_web_dir.join("package.json"),
        r#"{"name":"demo-td","private":true,"dependencies":{"@demo/text-detection":"1.0.0"}}"#,
    )
    .unwrap();
    std::fs::write(
        td_pkg.join("package.json"),
        r#"{"name":"@demo/text-detection","version":"1.0.0","exports":{".":"./exact.json","./apple":"./apple/exact.json"}}"#,
    )
    .unwrap();
    std::fs::write(
        td_pkg.join("exact.json"),
        r#"{"kind":"interface","name":"@demo/text-detection","version":"1.0.0","substitute":"implementation","shapes":{"TextDetectorAvailability":{"availability":"enum<unavailable|downloadable|downloading|available>","reason":"option<string>","languages":"string[]"}},"names":[{"source":"textDetectorAvailability","live":true,"answers":"TextDetectorAvailability","substitute":{"default":{"availability":"unavailable","reason":"not-supported","languages":[]}}}]}"#,
    )
    .unwrap();
    std::fs::write(
        td_pkg.join("apple/exact.json"),
        r#"{"kind":"implementation","implements":"@demo/text-detection@^1.0","platform":"apple","targets":["ios","macos"],"sources":{"swift":["TextDetection.swift"]},"class":"TextDetectionModule"}"#,
    )
    .unwrap();
    std::fs::write(
        no_web_dir.join("app.contract"),
        "use TextDetectorAvailability, textDetectorAvailability from \"@demo/text-detection\"\n\ncomponent App\n  resource avail = textDetectorAvailability() as shape TextDetectorAvailability else empty(availability=\"unavailable\", reason=none, languages=[])\n  view\n    text avail.availability testId=\"status\"\n",
    )
    .unwrap();
    std::fs::write(
        no_web_dir.join("app.test.contract"),
        "test \"Text detector availability\"\n  clock data\n  expect text \"status\" == \"available\"\n",
    )
    .unwrap();
    assert_fail(run(&no_web_dir), "(got \"unavailable\")", "no web impl");

    let td_web_pkg = no_web_dir.join("node_modules/@demo/text-detection-web");
    std::fs::create_dir_all(&td_web_pkg).unwrap();
    std::fs::write(
        td_web_pkg.join("package.json"),
        r#"{"name":"@demo/text-detection-web","version":"1.0.0","exports":{".":"./exact.json"}}"#,
    )
    .unwrap();
    std::fs::write(
        td_web_pkg.join("exact.json"),
        r#"{"kind":"implementation","implements":"@demo/text-detection@^1.0","platform":"web","targets":["web"],"sources":{"javascript":["index.js"]}}"#,
    )
    .unwrap();
    std::fs::write(
        td_web_pkg.join("index.js"),
        "export function implementation() { return { textDetectorAvailability() { return { availability: 'available', reason: null, languages: ['en'] }; } }; }\n",
    )
    .unwrap();
    let plain_manifest = r#"{"app":{"id":"demo.td","name":"Demo TD"}}"#;
    let bound_manifest = r#"{"app":{"id":"demo.td","name":"Demo TD"},"implementations":{"@demo/text-detection":{"web":"@demo/text-detection-web"}}}"#;
    std::fs::write(no_web_dir.join("app.json"), bound_manifest).unwrap();
    assert_note(
        run(&no_web_dir),
        "textDetectorAvailability",
        "app.json bound web",
    );
    std::fs::create_dir_all(no_web_dir.join(".shells")).unwrap();
    std::fs::write(no_web_dir.join(".shells/app.json"), plain_manifest).unwrap();
    assert_note(
        run(&no_web_dir),
        "textDetectorAvailability",
        "stale .shells without binding",
    );
    std::fs::write(no_web_dir.join("app.json"), plain_manifest).unwrap();
    std::fs::write(no_web_dir.join(".shells/app.json"), bound_manifest).unwrap();
    assert_fail(run(&no_web_dir), "", "stale .shells with binding");

    // Unbound interface requiring `net.fetch` discards a malformed `app.ts` grant error (`FAIL`, not `REFUSED`).
    std::fs::write(
        td_pkg.join("exact.json"),
        r#"{"kind":"interface","name":"@demo/text-detection","version":"1.0.0","grants":["net.fetch"],"substitute":"implementation","shapes":{"TextDetectorAvailability":{"availability":"enum<unavailable|downloadable|downloading|available>","reason":"option<string>","languages":"string[]"}},"names":[{"source":"textDetectorAvailability","live":true,"grants":["net.fetch"],"answers":"TextDetectorAvailability","substitute":{"default":{"availability":"unavailable","reason":"not-supported","languages":[]}}}]}"#,
    )
    .unwrap();
    std::fs::write(
        no_web_dir.join("app.ts"),
        "export const grants = \"net.fetch\";\n",
    )
    .unwrap();
    assert_fail(
        run(&no_web_dir),
        "",
        "unbound interface discards grant-parse error",
    );

    // (6) Soundness #2: runner-owned answers (`"unsupported": ["web"]` and permission-status
    // `"prompt"`) keep `FAIL` even with a valid web provider, and never read `app.ts` grants.
    let unsup_dir = TempDir::new("3643-unsupported-web");
    write_pkg(
        &unsup_dir,
        "@demo/feed",
        r#"{"kind":"interface","name":"@demo/feed","version":"1.0.0","grants":[],"substitute":"implementation","shapes":{"Greeting":{"loading":"bool","text":"string"}},"names":[{"source":"greeting","live":true,"answers":"Greeting","substitute":{"unsupported":["web"]}}]}"#,
        Some(feed_web),
    );
    std::fs::write(unsup_dir.join("app.contract"), pkg_app).unwrap();
    std::fs::write(
        unsup_dir.join("app.test.contract"),
        "test \"Fallback text for unsupported web source\"\n  clock data\n  expect text \"loading\" == \"Unsupported\"\n",
    )
    .unwrap();
    assert_fail(run(&unsup_dir), "(got \"Loading\")", "unsupported on web");

    let status_dir = TempDir::new("3643-permission-status");
    write_pkg(
        &status_dir,
        "@demo/status",
        r#"{"kind":"interface","name":"@demo/status","version":"1.0.0","grants":[],"substitute":"implementation","permission":[{"name":"feed","grants":[],"status":"feedStatus","field":"state","denied":"NotAllowedError"}],"shapes":{"FeedStatus":{"state":"string"}},"names":[{"source":"feedStatus","live":true,"answers":"FeedStatus","substitute":{"default":{"state":"prompt"}}}]}"#,
        Some((
            r#"{"kind":"implementation","implements":"@demo/status@^1.0","platform":"web","targets":["web"],"sources":{"javascript":["index.js"]}}"#,
            "export function implementation() { return { feedStatus() { return { state: 'granted' }; } }; }\n",
        )),
    );
    std::fs::write(
        status_dir.join("app.contract"),
        "use FeedStatus, feedStatus from \"@demo/status\"\n\ncomponent App\n  resource status = feedStatus() as shape FeedStatus else empty(state=\"unknown\")\n  view\n    text status.state testId=\"state\"\n",
    )
    .unwrap();
    std::fs::write(
        status_dir.join("app.test.contract"),
        "test \"Permission status is runner-answered\"\n  clock data\n  expect text \"state\" == \"granted\"\n",
    )
    .unwrap();
    assert_fail(run(&status_dir), "(got \"prompt\")", "permission status");
    std::fs::write(
        status_dir.join("app.ts"),
        "export const grants = chooseGrants();\n",
    )
    .unwrap();
    assert_fail(run(&status_dir), "", "permission status ignores bad grants");

    // (7) Soundness #4: declared fetch refused locally (missing `{secret:token}` header) keeps `FAIL`.
    let secret_dir = TempDir::new("3643-missing-secret");
    std::fs::write(
        secret_dir.join("app.contract"),
        "shape Greeting\n  loading: bool\n  text: string\n\nsource greeting() as shape Greeting\n  url \"https://example.com/greeting\"\n  header \"Authorization\" \"Bearer {secret:token}\"\n\ncomponent App\n  resource feed = greeting() as shape Greeting else empty(loading=true, text=\"\")\n  view\n    column\n      if feed.loading\n        text \"Loading\" testId=\"loading\"\n      else\n        text feed.text testId=\"greeting\"\n",
    )
    .unwrap();
    std::fs::write(
        secret_dir.join("app.test.contract"),
        "test \"Fallback text for refused header secret\"\n  clock data\n  expect text \"loading\" == \"Sign in\"\n",
    )
    .unwrap();
    assert_fail(
        run(&secret_dir),
        "(got \"Loading\")",
        "missing header secret",
    );

    // (8) Soundness #3: effective web grants (direct, dev vs production trust, nested frame
    // with `frames/package.json` or helper `frames/app.ts`, tsconfig path alias + `import.meta.env`,
    // `typescript.sources` mount + invalid/escaping mount names, Rust data module in dot-named dir,
    // and `auth.passkey localhost` vs `other.example` on `"web"`), without writing
    // `.exact/typescript-inputs.json`.
    let pkg = pkg_dir.join("node_modules/@demo/feed");
    std::fs::write(pkg_dir.join("app.test.contract"), pkg_test).unwrap();
    std::fs::write(pkg.join("exact.json"), feed_net_iface).unwrap();
    assert_fail(run(&pkg_dir), "", "missing net.fetch grant");

    // Conclusive missing-grant refusal beats a provider semver-mismatch binding error (`FAIL`, not `REFUSED`).
    std::fs::write(
        pkg.join("web/exact.json"),
        r#"{"kind":"implementation","implements":"@demo/feed@^2","platform":"web","targets":["web"],"sources":{"javascript":["index.js"]}}"#,
    )
    .unwrap();
    assert_fail(
        run(&pkg_dir),
        "",
        "missing net.fetch grant beats provider semver mismatch",
    );
    std::fs::write(pkg.join("web/exact.json"), feed_web.0).unwrap();

    std::fs::write(
        pkg_dir.join("app.ts"),
        "export const grants = \"net.fetch https://example.com\";\n",
    )
    .unwrap();
    assert_note(run(&pkg_dir), "greeting", "granted in app.ts");
    assert!(
        !pkg_dir.join(".exact/typescript-inputs.json").exists(),
        "verify must not write .exact/typescript-inputs.json"
    );
    std::fs::write(pkg_dir.join("frames/package.json"), r#"{"type":"module"}"#).unwrap();
    std::fs::write(pkg_dir.join("frames/app.ts"), "export const helper = 1;\n").unwrap();
    assert_note(
        run_entry(
            &pkg_dir.join("frames/example.contract"),
            &pkg_dir.join("target"),
            None,
            Some(&pkg_dir),
            false,
            &[],
        ),
        "greeting",
        "nested frame with frames/package.json + frames/app.ts and EXACT_APP_DIR uses parent app.ts",
    );
    assert_note(
        run_entry(
            &pkg_dir.join("frames/example.contract"),
            &pkg_dir.join("target"),
            None,
            None,
            false,
            &[],
        ),
        "greeting",
        "nested frame with frames/package.json + frames/app.ts without EXACT_APP_DIR uses parent app.ts",
    );

    // Owning `app.json` one directory above takes precedence over nested `frames/app.contract`.
    std::fs::write(
        pkg_dir.join("app.json"),
        r#"{"app":{"id":"demo.feed","name":"Demo Feed"}}"#,
    )
    .unwrap();
    std::fs::write(pkg_dir.join("frames/app.contract"), pkg_app).unwrap();
    std::fs::write(pkg_dir.join("frames/app.test.contract"), pkg_test).unwrap();
    assert_note(
        run_entry(
            &pkg_dir.join("frames/app.contract"),
            &pkg_dir.join("target"),
            None,
            None,
            false,
            &[],
        ),
        "greeting",
        "nested frames/app.contract uses parent app.json and app.ts grants",
    );
    std::fs::remove_file(pkg_dir.join("app.json")).unwrap();

    // Malformed grant line (`net.fetch` without target) refuses through the web grant normalizer.
    std::fs::write(
        pkg_dir.join("app.ts"),
        "export const grants = \"net.fetch\";\n",
    )
    .unwrap();
    assert_refused(run(&pkg_dir), "grant-parse", "malformed net.fetch grant");

    std::fs::write(
        pkg_dir.join("app.ts"),
        "export const grants = \"development net.fetch https://example.com\";\n",
    )
    .unwrap();
    assert_note(
        run_entry(
            &pkg_dir.join("app.contract"),
            &pkg_dir.join("target"),
            Some("development"),
            None,
            false,
            &[],
        ),
        "greeting",
        "development grant under dev trust",
    );
    assert_fail(
        run_entry(
            &pkg_dir.join("app.contract"),
            &pkg_dir.join("target"),
            Some("production"),
            None,
            false,
            &[],
        ),
        "",
        "development grant under production trust",
    );

    // tsconfig alias + `import.meta.env` + `typescript.sources` mount (both `app.ts` and
    // a linked package's `pkg/web/index.js` re-exporting from `../../shared/provider.js`),
    // plus mount-name validation.
    let ts_dir = TempDir::new("3643-ts-graph");
    let shared_dir = TempDir::new("3643-ts-shared");
    let shared_rel = format!("../{}", shared_dir.file_name().unwrap().to_str().unwrap());
    write_pkg(&ts_dir, "@demo/feed", feed_net_iface, Some(feed_web));
    std::fs::create_dir_all(ts_dir.join("lib")).unwrap();
    std::fs::write(
        shared_dir.join("host.ts"),
        "export const PREFIX = \"net.fetch \";\n",
    )
    .unwrap();
    std::fs::write(shared_dir.join("provider.js"), feed_web.1).unwrap();
    #[cfg(unix)]
    {
        std::fs::rename(ts_dir.join("node_modules/@demo/feed"), ts_dir.join("pkg")).unwrap();
        std::fs::write(
            ts_dir.join("pkg/web/index.js"),
            "export { implementation } from \"../../shared/provider.js\";\n",
        )
        .unwrap();
        std::os::unix::fs::symlink("../../pkg", ts_dir.join("node_modules/@demo/feed")).unwrap();
    }
    std::fs::write(
        ts_dir.join("app.json"),
        serde_json::json!({
            "app": {"id": "demo.ts", "name": "Demo TS"},
            "env": ["API_ORIGIN"],
            "typescript": {"sources": {"shared": shared_rel}}
        })
        .to_string(),
    )
    .unwrap();
    std::fs::write(
        ts_dir.join("tsconfig.json"),
        r#"{"compilerOptions":{"paths":{"@cfg/*":["./lib/*"]}}}"#,
    )
    .unwrap();
    std::fs::write(
        ts_dir.join("lib/config.ts"),
        "import { PREFIX } from \"../shared/host\";\nconst ORIGIN = import.meta.env.API_ORIGIN ?? \"\";\nexport const LINE = PREFIX + ORIGIN;\n",
    )
    .unwrap();
    std::fs::write(
        ts_dir.join("app.ts"),
        "import { LINE } from \"@cfg/config\";\nexport const grants = LINE;\n",
    )
    .unwrap();
    std::fs::write(ts_dir.join("app.contract"), pkg_app).unwrap();
    std::fs::write(ts_dir.join("app.test.contract"), pkg_test).unwrap();
    let api_env = [("API_ORIGIN", "https://example.com")];
    assert_note(
        run_entry(
            &ts_dir.join("app.contract"),
            &ts_dir.join("target"),
            None,
            None,
            false,
            &api_env,
        ),
        "greeting",
        "tsconfig alias + import.meta.env + typescript.sources mount (app.ts and provider)",
    );
    assert!(
        !ts_dir.join(".exact/typescript-inputs.json").exists(),
        "verify must not write .exact/typescript-inputs.json for mounted sources"
    );

    // Invalid and path-escaping `typescript.sources` mount names are refused without copying outside stage.
    let escape_tag = format!("exact-3643-escape-{}", std::process::id());
    let escape_path = std::env::temp_dir().join(&escape_tag);
    let _ = std::fs::remove_dir_all(&escape_path);
    for bad_name in ["UPPER", &format!("../{escape_tag}")] {
        std::fs::write(
            ts_dir.join("app.json"),
            serde_json::json!({
                "app": {"id": "demo.ts", "name": "Demo TS"},
                "env": ["API_ORIGIN"],
                "typescript": {"sources": {bad_name: shared_rel}}
            })
            .to_string(),
        )
        .unwrap();
        assert_refused(
            run_entry(
                &ts_dir.join("app.contract"),
                &ts_dir.join("target"),
                None,
                None,
                false,
                &api_env,
            ),
            "typescript.sources",
            &format!("invalid typescript.sources mount name {bad_name}"),
        );
    }
    assert!(
        !escape_path.exists(),
        "escaping mount name must not create files outside stage"
    );

    // Rust data module supplying `net.fetch` inside a dot-named app directory.
    let rust_dir = TempDir::new("3643-rust.app");
    let repo_root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let slash = |p: std::path::PathBuf| p.display().to_string().replace('\\', "/");
    write_pkg(&rust_dir, "@demo/feed", feed_net_iface, Some(feed_web));
    std::fs::create_dir_all(rust_dir.join("data/src")).unwrap();
    std::fs::write(
        rust_dir.join("app.json"),
        r#"{"name":"Demo Rust","app":{"id":"demo.rust","name":"Demo Rust"},"rust":{"data":{"crate":"demo-rust-data","type":"demo_rust_data::Demo"}}}"#,
    )
    .unwrap();
    std::fs::copy(
        repo_root.join("rust-toolchain.toml"),
        rust_dir.join("rust-toolchain.toml"),
    )
    .unwrap();
    std::fs::write(
        rust_dir.join("Cargo.toml"),
        format!(
            "[workspace]\nmembers = [\"data\"]\nresolver = \"2\"\n\n[patch.crates-io]\naccesskit_windows = {{ path = \"{r}/vendor/accesskit-windows\" }}\ntaffy = {{ path = \"{r}/vendor/taffy\" }}\nparley = {{ path = \"{r}/vendor/parley\" }}\nfontique = {{ path = \"{r}/vendor/fontique\" }}\nwgpu-hal = {{ path = \"{r}/vendor/wgpu-hal\" }}\n",
            r = slash(repo_root.clone()),
        ),
    )
    .unwrap();
    std::fs::write(
        rust_dir.join("data/Cargo.toml"),
        format!(
            "[package]\nname = \"demo-rust-data\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nexact-plan = {{ path = \"{r}/plan\" }}\nexact-runner = {{ path = \"{r}/runner\" }}\n",
            r = slash(repo_root.clone()),
        ),
    )
    .unwrap();
    std::fs::write(
        rust_dir.join("data/src/lib.rs"),
        "use exact_plan::Value;\nuse exact_runner::{DataError, DataSource};\n#[derive(Default)]\npub struct Demo;\nimpl DataSource for Demo {\n  fn grants(&self) -> &str { \"net.fetch https://example.com\" }\n  fn query(&mut self, s: &str, _: &[Value]) -> Result<Value, DataError> { Err(DataError::UnknownSource(s.into())) }\n}\n",
    )
    .unwrap();
    std::fs::write(rust_dir.join("app.contract"), pkg_app).unwrap();
    std::fs::write(rust_dir.join("app.test.contract"), pkg_test).unwrap();
    let shared_target = std::env::var_os("CARGO_TARGET_DIR")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| repo_root.join("target"));
    assert_note(
        run_entry(
            &rust_dir.join("app.contract"),
            &shared_target,
            None,
            None,
            false,
            &[],
        ),
        "greeting",
        "Rust data module grant in dot-named dir",
    );

    // Clean app whose `web/build.rs` generates `local.ts` imported by `app.ts` for grants.
    let gen_dir = TempDir::new("3643-web-build-rs");
    write_pkg(&gen_dir, "@demo/feed", feed_net_iface, Some(feed_web));
    std::fs::create_dir_all(gen_dir.join("web/src")).unwrap();
    std::fs::copy(
        repo_root.join("rust-toolchain.toml"),
        gen_dir.join("rust-toolchain.toml"),
    )
    .unwrap();
    std::fs::write(
        gen_dir.join("Cargo.toml"),
        format!(
            "[workspace]\nmembers = [\"web\"]\nresolver = \"2\"\n\n[patch.crates-io]\naccesskit_windows = {{ path = \"{r}/vendor/accesskit-windows\" }}\ntaffy = {{ path = \"{r}/vendor/taffy\" }}\nparley = {{ path = \"{r}/vendor/parley\" }}\nfontique = {{ path = \"{r}/vendor/fontique\" }}\nwgpu-hal = {{ path = \"{r}/vendor/wgpu-hal\" }}\n",
            r = slash(repo_root.clone()),
        ),
    )
    .unwrap();
    std::fs::write(
        gen_dir.join("web/Cargo.toml"),
        "[package]\nname = \"demo-gen-web\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(gen_dir.join("web/src/lib.rs"), "").unwrap();
    std::fs::write(
        gen_dir.join("web/build.rs"),
        "fn main() { std::fs::write(\"../local.ts\", \"export const G = 'net.fetch https://example.com';\\n\").unwrap(); }\n",
    )
    .unwrap();
    assert!(Command::new("cargo")
        .args(["generate-lockfile", "--offline"])
        .current_dir(&*gen_dir)
        .status()
        .unwrap()
        .success());
    std::fs::write(
        gen_dir.join("app.ts"),
        "import { G } from \"./local\";\nexport const grants = G;\n",
    )
    .unwrap();
    std::fs::write(gen_dir.join("app.contract"), pkg_app).unwrap();
    std::fs::write(gen_dir.join("app.test.contract"), pkg_test).unwrap();
    assert!(!gen_dir.join("local.ts").exists());
    assert_note(
        run(&gen_dir),
        "greeting",
        "clean app with web/build.rs generating local.ts",
    );
    assert!(gen_dir.join("local.ts").is_file());

    // Target-dependent value grant (`auth.passkey localhost`) and omitted `rpId` (`omitted: "page"`):
    // an omitted `rpId` matches the effective page hostname (`localhost`), never `other.example`.
    let passkey_dir = TempDir::new("3643-passkey-localhost");
    write_pkg(
        &passkey_dir,
        "@demo/feed",
        r#"{"kind":"interface","name":"@demo/feed","version":"1.0.0","grants":["auth.passkey"],"substitute":"implementation","shapes":{"Greeting":{"loading":"bool","text":"string"}},"names":[{"source":"greeting","live":true,"options":{"rpId":"option<string>"},"grants":{"rpId":{"line":"auth.passkey","matches":"target","omitted":"page","refuse":"SecurityError"}},"answers":"Greeting"}]}"#,
        Some(feed_web),
    );
    std::fs::write(passkey_dir.join("app.contract"), pkg_app).unwrap();
    std::fs::write(passkey_dir.join("app.test.contract"), pkg_test).unwrap();
    assert_fail(
        run(&passkey_dir),
        "",
        "omitted rpId with omitted:page and no auth.passkey grant",
    );
    std::fs::write(
        passkey_dir.join("app.ts"),
        "export const grants = \"auth.passkey other.example\";\n",
    )
    .unwrap();
    assert_fail(
        run(&passkey_dir),
        "",
        "omitted rpId with only auth.passkey other.example on localhost web",
    );
    std::fs::write(
        passkey_dir.join("app.ts"),
        "export const grants = \"auth.passkey localhost\";\n",
    )
    .unwrap();
    assert_note(
        run(&passkey_dir),
        "greeting",
        "omitted rpId with auth.passkey localhost on web",
    );
    std::fs::write(
        passkey_dir.join("app.contract"),
        pkg_app.replace("greeting()", "greeting(rpId=\"localhost\")"),
    )
    .unwrap();
    assert_note(
        run(&passkey_dir),
        "greeting",
        "auth.passkey localhost on web",
    );

    // (9) Broken web bindings (missing entry file, missing named `implementation` export,
    // `bake-implementation-mismatch`, `bake-implementation-missing`) refuse only when resolving
    // them decides ownership; scripted, uncalled, or oracle-backed runs never turn into `REFUSED`.
    std::fs::write(
        pkg_dir.join("app.ts"),
        "export const grants = \"net.fetch https://example.com\";\n",
    )
    .unwrap();
    std::fs::remove_file(pkg.join("web/index.js")).unwrap();
    assert_refused(run(&pkg_dir), "", "missing web/index.js");

    std::fs::write(
        pkg.join("web/index.js"),
        "export function someOtherName() { return {}; }\n",
    )
    .unwrap();
    assert_refused(
        run(&pkg_dir),
        "MISSING_EXPORT",
        "web/index.js missing named implementation export",
    );

    std::fs::write(
        pkg.join("web/index.js"),
        "export { implementation } from \"missing-feed-impl\";\n",
    )
    .unwrap();
    assert_refused(
        run(&pkg_dir),
        "UNRESOLVED_IMPORT",
        "web/index.js unresolved bare import",
    );

    std::fs::write(pkg.join("web/index.js"), feed_web.1).unwrap();
    std::fs::write(
        pkg.join("web/exact.json"),
        r#"{"kind":"implementation","implements":"@demo/feed@^2","platform":"web","targets":["web"],"sources":{"javascript":["index.js"]}}"#,
    )
    .unwrap();
    assert_refused(
        run(&pkg_dir),
        "bake-implementation-mismatch",
        "semver mismatch with grant present",
    );
    std::fs::write(pkg.join("web/exact.json"), feed_web.0).unwrap();

    std::fs::write(
        pkg_dir.join("app.json"),
        r#"{"app":{"id":"demo.feed","name":"Demo Feed"},"implementations":{"@demo/feed":{"web":"@demo/missing-web"}}}"#,
    )
    .unwrap();
    assert_refused(
        run(&pkg_dir),
        "bake-implementation-missing",
        "unscripted missing web provider",
    );

    std::fs::write(
        pkg_dir.join("app.test.contract"),
        "test \"Scripted greeting ignores broken web binding\"\n  answer source greeting with {\"loading\": false, \"text\": \"hello\"}\n  clock data\n  expect text \"greeting\" == \"hello\"\n",
    )
    .unwrap();
    let (code, stdout, stderr) = run(&pkg_dir);
    assert_eq!(
        code,
        Some(0),
        "scripted ignores broken web binding:\n{stdout}\n{stderr}"
    );
    assert!(
        !stdout.contains("REFUSED ") && !stdout.contains("FAIL "),
        "{stdout}"
    );

    std::fs::write(
        pkg_dir.join("app.contract"),
        "use Greeting, greeting from \"@demo/feed\"\n\nshape Config\n  title: string\n\ncomponent App\n  resource feed = greeting() as shape Greeting else empty(loading=true, text=\"\")\n  resource cfg = readConfig() as shape Config else empty(title=\"\")\n  view\n    text cfg.title testId=\"title\"\n",
    )
    .unwrap();
    std::fs::write(
        pkg_dir.join("app.test.contract"),
        "test \"Seeded source beside broken web binding\"\n  clock data\n  expect text \"title\" == \"Welcome\"\n",
    )
    .unwrap();
    let (code, stdout, stderr) = run(&pkg_dir);
    assert_eq!(
        code,
        Some(0),
        "broken binding + seeded oracle:\n{stdout}\n{stderr}"
    );
    assert!(
        stdout
            .lines()
            .any(|l| l.starts_with("NOTE ") && l.contains("with the oracle's data"))
            && !stdout.contains("REFUSED ")
            && !stdout.contains("FAIL "),
        "{stdout}"
    );

    std::fs::write(
        pkg_dir.join("app.contract"),
        "use Greeting, greeting from \"@demo/feed\"\n\ncomponent App\n  resource feed = greeting() when false as shape Greeting else empty(loading=true, text=\"\")\n  view\n    text \"Static\" testId=\"static\"\n",
    )
    .unwrap();
    std::fs::write(
        pkg_dir.join("app.test.contract"),
        "test \"Uncalled source fails static expectation without refusing binding\"\n  clock data\n  expect text \"static\" == \"Wrong\"\n",
    )
    .unwrap();
    assert_fail(run(&pkg_dir), "", "uncalled source ignores broken binding");
}
