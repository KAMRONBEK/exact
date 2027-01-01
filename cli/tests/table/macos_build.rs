use super::*;

#[cfg(target_os = "macos")]
#[test]
#[ignore = "compiles two macOS release bundles with Xcode"]
fn macos_exports_report_the_same_swift_workspace() {
    let app = Scratch::new(&[
        (
            "app.contract",
            b"component App:\n  view:\n    text \"Hi\"\n",
        ),
        (
            "app.json",
            br#"{"app":{"id":"dev.example.hi","name":"Hi"}}"#,
        ),
    ]);
    let work = app
        .0
        .canonicalize()
        .unwrap()
        .join(".exact/build/macos/work");
    for out in ["first", "second"] {
        let args = ["build", "macos", "--release", "--unsigned", "--out", out].map(String::from);
        let build = exact_cli::run(&args, &app.0);
        assert_eq!(build.verdict, Verdict::Pass, "{:?}", build.findings);
        assert_eq!(
            build.result["bundle"],
            serde_json::json!(app.0.join(out).join("Hi.app"))
        );
        assert_eq!(build.result["compiler_work"], serde_json::json!(work));
        assert!(work.join("Scene.swift").is_file());
    }
}

#[test]
fn build_macos_dmg_and_sign_identity_refusal_matrix_and_plan_contract() {
    let app: &[(&str, &[u8])] = &[("app.contract", b"component App\n  view\n    text \"hi\"\n")];

    // `--dmg` on non-macos host is refused loudly.
    let (web_dmg, _) = run("exact build web --release --dmg", app);
    assert_eq!(web_dmg.verdict, Verdict::Usage);
    assert_eq!(web_dmg.findings[0].id, "cli.host-unsupported");

    // Distribution signing has its own admission rules.
    let (ios_sign, _) = run("exact build ios --release --sign-identity DevID", app);
    assert_eq!(ios_sign.verdict, Verdict::Usage);
    assert_eq!(ios_sign.findings[0].id, "cli.unexpected-argument");

    // `--dmg` without `--release` on macOS is refused loudly.
    let (dev_dmg, _) = run("exact build macos --dmg", app);
    assert_eq!(dev_dmg.verdict, Verdict::Usage);
    assert_eq!(dev_dmg.findings[0].id, "cli.argument-malformed");

    // `--sign-identity` without `--release` on macOS is refused loudly.
    let (dev_sign, _) = run("exact build macos --sign-identity DevID", app);
    assert_eq!(dev_sign.verdict, Verdict::Usage);
    assert_eq!(dev_sign.findings[0].id, "cli.argument-malformed");

    // `--sign-identity` combined with `--unsigned` is refused loudly.
    let (both, _) = run(
        "exact build macos --release --unsigned --sign-identity DevID",
        app,
    );
    assert_eq!(both.verdict, Verdict::Usage);
    assert_eq!(both.findings[0].id, "cli.argument-malformed");

    // `--plan` dry-run with `--dmg` passes with schema-valid null packaging fields and `distributable: false`.
    let (plan, _) = run("exact build macos --release --dmg --plan", app);
    assert_eq!(plan.verdict, Verdict::Pass, "{:#?}", plan.findings);
    if !cfg!(target_os = "macos") {
        assert_eq!(
            plan.result.get("build_mode"),
            Some(&serde_json::Value::Null)
        );
        let (build, _) = run("exact build macos --release --unsigned", app);
        assert_ne!(build.verdict, Verdict::Pass);
        assert!(build.findings[0].message.contains("Xcode"));
    }
    assert_eq!(plan.result["dmg"], serde_json::Value::Null);
    assert_eq!(plan.result["dsym_archive"], serde_json::Value::Null);
    assert_eq!(
        plan.result.get("compiler_work"),
        Some(&serde_json::Value::Null)
    );
    assert_eq!(plan.result["symbol_archive"], serde_json::Value::Null);
    assert_eq!(plan.result["distributable"], serde_json::json!(false));

    // `exact dev macos --pick` is refused loudly.
    let (pick_mac, _) = run("exact dev macos --pick --once", app);
    assert_eq!(pick_mac.verdict, Verdict::Environment);
    assert_eq!(pick_mac.findings[0].id, "dev.refused");

    // `exact check <host>` reports plan-admission refusals with source ranges across ios/macos/android.
    let unsupported: &[(&str, &[u8])] = &[(
        "app.contract",
        b"component App:\n  view:\n    button \"Hello\" user-select=\"text\"\n",
    )];
    for cmd in [
        "exact check ios app.contract",
        "exact check macos app.contract",
        "exact check android app.contract",
    ] {
        let (checked, _) = run(cmd, unsupported);
        assert_eq!(checked.verdict, Verdict::Findings, "{cmd}: {checked:?}");
        let finding = checked
            .findings
            .iter()
            .find(|f| f.actual.as_deref() == Some("value.style.user_select"))
            .unwrap_or_else(|| {
                panic!(
                    "{cmd} missing value.style.user_select: {:?}",
                    checked.findings
                )
            });
        let range = finding
            .range
            .as_ref()
            .unwrap_or_else(|| panic!("{cmd} finding must carry a source range: {finding:?}"));
        assert_eq!(range.line, 3, "{cmd}: {range:?}");
    }
}

#[test]
fn build_macos_notarization_requires_an_explicit_direct_release_identity() {
    let app: &[(&str, &[u8])] = &[(
        "app.contract",
        b"component App:\n  view:\n    text \"hi\"\n",
    )];
    for bad in [
        "web --release --sign-identity Example",
        "macos --release",
        "macos --release --unsigned --sign-identity Example",
        "macos --release --profile app-store --sign-identity Example",
        "macos --sign-identity Example",
        "macos --release --sign-identity -",
    ] {
        let cmd = format!("exact build {bad} --plan --notary-profile Local");
        let (refusal, _) = run(&cmd, app);
        assert_eq!(refusal.verdict, Verdict::Usage, "{cmd}");
    }
    let base = "exact build macos --release --sign-identity Example --plan";
    for (args, verdict) in [
        ("--notary-key test.p8 --notary-key-id ID", Verdict::Pass),
        (
            "--notary-key test.p8 --notary-key-id ID --notary-issuer UUID",
            Verdict::Pass,
        ),
        (
            "--notary-profile Local --notary-key test.p8 --notary-key-id ID",
            Verdict::Usage,
        ),
        ("--notary-key test.p8", Verdict::Usage),
        ("--notary-issuer UUID", Verdict::Usage),
    ] {
        let (out, _) = run(&format!("{base} {args}"), app);
        assert_eq!(out.verdict, verdict, "{args}");
        assert!(!out.result.to_string().contains("test.p8"));
    }
    let (preview, _) = run(
        "exact build macos --release --sign-identity Example --notary-profile Local --dmg --plan",
        app,
    );
    assert_eq!(preview.verdict, Verdict::Pass, "{:?}", preview.findings);
    assert_eq!(preview.result["notarized"], false);
    assert_eq!(preview.result["distributable"], false);
}

/// A development build opens in a host that can have more than the app uses. It still refuses
/// each kind of declaration that AppKit lacks.
#[cfg(target_os = "macos")]
#[test]
fn a_development_build_refuses_what_check_refuses() {
    for (key, element) in [
        (
            "node.Audio",
            r#"audio "https://example.com/a.mp3" controls=true"#,
        ),
        ("prop.orientationlock", r#"view orientationlock="current""#),
        ("style.filter", r#"view filter="hue-rotate(20deg)""#),
        (
            "value.style.user_select",
            r#"button "Hello" user-select="text""#,
        ),
    ] {
        let source = format!("component App:\n  view:\n    {element}\n");
        let files: Files = &[("app.contract", source.as_bytes())];
        let (check, _) = run("exact check macos", files);
        let expected = finding(&check, key).unwrap_or_else(|| panic!("{:?}", check.findings));
        let (build, _) = run("exact build macos --unsigned", files);
        let refused = finding(&build, key).unwrap_or_else(|| panic!("{key}: {build:?}"));
        assert_eq!(build.exit_code, 1);
        assert_eq!(refused.message, expected.message);
        assert_eq!(refused.range, expected.range);
    }
}

#[test]
fn mac_host_packs_require_one_pinned_operation() {
    let hello: Files = &[(
        "app.contract",
        b"component App:\n  view:\n    text \"Hello\"\n",
    )];
    for bad in [
        "ios --release --export-host-pack",
        "macos --release --host-pack Pack --allow-unpinned-host-pack",
        "macos --release --host-pack Pack --export-host-pack",
    ] {
        let cmd = format!("exact build {bad} --plan");
        let (refusal, _) = run(&cmd, &[]);
        assert_eq!(refusal.verdict, Verdict::Usage, "{cmd}");
    }
    for flags in [
        "--host-pack Pack",
        "--export-host-pack",
        "--release --host-pack Pack",
        "--release --export-host-pack",
    ] {
        let cmd = format!("exact build macos --plan {flags}");
        let (preview, _) = run(&cmd, hello);
        assert_eq!(
            preview.verdict,
            Verdict::Pass,
            "{cmd}: {:?}",
            preview.findings
        );
        assert!(preview.result["macos_host_pack"].is_null());
    }
}

/// The source line of the one finding that contains each of `needles`.
fn lines(out: &exact_op::Envelope, needles: &[&str]) -> Vec<Option<usize>> {
    let line = |needle: &&str| {
        let mut named = out.findings.iter().filter(|f| f.message.contains(*needle));
        let finding = named.next()?;
        assert!(named.next().is_none(), "{needle}: {:?}", out.findings);
        Some(finding.range.as_ref()?.line)
    };
    needles.iter().map(line).collect()
}

#[test]
fn a_missing_grant_is_reported_at_the_first_call_that_needs_it() {
    let module =
        include_bytes!("../../../modules/schema/src/local/install/storage/module.contract");
    let provider =
        include_bytes!("../../../modules/schema/src/local/install/storage/Provider.swift");
    let swift = include_bytes!("../../../modules/schema/src/local/install/storage/Files.swift");
    let manifest = br#"{"app":{"id":"org.example.grants","name":"Grants"},
        "packages":["@exact/clipboard","@exact/notifications","@exact/sign-in","local/storage"],
        "config":{"@exact/sign-in":{"apple.clientId":"org.example.grants"}}}"#;
    let calls = r#"use writeText from "@exact/clipboard"
use clearAppBadge, setAppBadge from "@exact/notifications"
use signInWithApple, SignInCredential from "@exact/sign-in"
use removeFile from "local/storage"
component App:
  mutation signed as shape SignInCredential
  mutation removed as shape bool
  action copy:
    writeText(text="Tea")
  action count:
    setAppBadge(count=1)
  action clear:
    clearAppBadge()
  action sign:
    send signed = signInWithApple(nonce="nonce-1")
  action remove:
    send removed = removeFile(name="tea", cache=false)
  view:
    column:
      button "Copy" press=copy
      button "Count" press=count
      button "Clear" press=clear
      button "Sign in" press=sign
      button "Remove" press=remove
"#;
    let files: Files = &[
        ("app.json", manifest),
        ("app.contract", calls.as_bytes()),
        ("modules/storage/module.contract", module),
        ("modules/storage/apple/Provider.swift", provider),
        ("modules/storage/apple/Files.swift", swift),
    ];
    let grants = [
        "Add `clipboard.write` to grants in app.json.",
        "Add `notifications.deliver` to grants in app.json.",
        "Add `signin.apple` to grants in app.json.",
        "Add `storage.files` to grants in app.json.",
    ];
    for command in [
        "exact check macos",
        "exact check ios",
        "exact build macos --plan",
    ] {
        let (out, _) = run(command, files);
        let expected = [9, 11, 15, 17].map(Some);
        assert_eq!(lines(&out, &grants), expected, "{command}: {out:?}");
    }

    let export = b"component App:\n  action export:\n    saveFile(\"note\", text=\"Tea\", suggestedName=\"Tea.md\")\n  view:\n    button \"Export\" press=export\n";
    let (out, _) = run("exact check macos", &[("app.contract", export)]);
    assert_eq!(lines(&out, &["fs.write doc:/"]), [Some(3)], "{out:?}");

    let midi = b"type Midi = { state: string }\ncomponent App:\n  resource midi = exactMIDI() as shape Midi\n  view:\n    text midi.state\n";
    for host in ["macos", "ios"] {
        let (out, _) = run(&format!("exact check {host}"), &[("app.contract", midi)]);
        let keys = ["`resource.exactMIDI`", "`completion.exactMIDI`"];
        assert_eq!(lines(&out, &keys), [Some(3); 2], "{host}: {out:?}");
    }
}

/// Every host refuses the built-in MIDI under the grant too, so none offers the grant.
#[test]
fn midi_names_the_module_to_install_and_never_a_grant() {
    let manifest = br#"{"app":{"id":"org.example.midi","name":"Midi"}}"#;
    let granted = b"export const grants = 'device.midi purpose.midi';\n";
    let strings = br#"{"purpose.midi":"Plays."}"#;
    let access = b"type Midi = { state: string }\ncomponent App:\n  resource midi = exactMIDI() as shape Midi\n  action connect:\n    requestMIDIAccess()\n  view:\n    button midi.state press=connect\n";
    // The notes that an app sends to no device need no grant.
    let log = b"type Message = { output: string, data: number[], timeStamp: number }\ntype Midi = { sent: Message[] }\ncomponent App:\n  resource midi = exactMIDI() as shape Midi\n  action log:\n    sendMIDI(\"\", [144, 60, 100])\n  view:\n    button `${midi.sent.length}` press=log\n";
    let install = "`exact module install midi`";
    for host in ["web", "ios", "macos", "android", "linux", "windows"] {
        // Linux checks app.ts before it looks at the plan.
        let grants = if host == "linux" {
            &[false][..]
        } else {
            &[false, true]
        };
        for (source, granting) in [(&access[..], grants), (&log[..], &[false])] {
            for &grant in granting {
                let mut files: Vec<(&str, &[u8])> =
                    vec![("app.json", manifest), ("app.contract", source)];
                if grant {
                    files.push(("app.ts", granted));
                    files.push(("strings/en.json", strings));
                }
                let (out, _) = run(&format!("exact check {host}"), &files);
                let said = format!("{:?}", out.findings);
                assert_ne!(out.exit_code, 0, "{host}: {said}");
                for named in [install, "standalone iOS, macOS and Android apps"] {
                    assert!(said.contains(named), "{host} {grant}: {said}");
                }
                for wrong in ["device.midi", "purpose.midi", "on the other hosts"] {
                    assert!(!said.contains(wrong), "{host} {grant}: {said}");
                }
            }
        }
    }
}

#[test]
fn a_missing_grant_names_the_first_call_and_its_file() {
    let manifest =
        br#"{"app":{"id":"org.example.first","name":"First"},"packages":["@exact/clipboard"]}"#;
    let copies = "use writeText from \"@exact/clipboard\"\n";
    let second = "component Second:\n  action again:\n    writeText(text=\"Tea\")\n  view:\n    button \"Again\" press=again\n";
    let app = |calls: &str| {
        format!("component App:\n{calls}  view:\n    column:\n      Second()\n      button \"Copy\" press=copy\n")
    };
    let copy = "  action copy:\n    writeText(text=\"Tea\")\n";
    let both = format!("{copies}{}{second}", app(copy));
    let imported = format!(
        "use Second from \"./second.contract\"\n{}",
        app("  state copied = false\n  action copy:\n    copied = true\n")
    );
    let part = format!("\n\n{copies}{second}");
    let one: Files = &[("app.json", manifest), ("app.contract", both.as_bytes())];
    let two: Files = &[
        ("app.json", manifest),
        ("app.contract", imported.as_bytes()),
        ("second.contract", part.as_bytes()),
    ];
    // The app comes before its watch, whatever the lines.
    let watched =
        br#"{"app":{"id":"org.example.first","name":"First"},"packages":["@exact/clipboard"],
        "watch":{"source":"watch.contract","component":"Second"}}"#;
    let late = format!("\n\n\n{both}");
    let wrist = format!("{copies}{second}");
    let watch: Files = &[
        ("app.json", watched),
        ("app.contract", late.as_bytes()),
        ("watch.contract", wrist.as_bytes()),
    ];
    for (files, place) in [
        (one, ("app.contract", 4)),
        (two, ("second.contract", 6)),
        (watch, ("app.contract", 7)),
    ] {
        for command in [
            "exact check macos",
            "exact check ios",
            "exact build macos --plan",
        ] {
            let (out, _) = run(command, files);
            let [finding] = &out.findings[..] else {
                panic!("{command}: {out:?}");
            };
            let range = finding.range.as_ref().expect(command);
            assert_eq!(
                (range.file.as_str(), range.line),
                place,
                "{command}: {out:?}"
            );
        }
    }

    #[cfg(unix)]
    {
        let dir = Scratch::new(two);
        let link = dir.0.join("link");
        std::os::unix::fs::symlink(&dir.0, &link).unwrap();
        let out = exact_cli::run(&["build", "macos", "--plan"].map(String::from), &link);
        let range = out.findings[0].range.as_ref().expect("a linked folder");
        assert_eq!((range.file.as_str(), range.line), ("second.contract", 6));
    }
}

#[test]
fn a_macos_plan_refuses_the_source_that_the_build_refuses() {
    let week = b"component App:\n  state due = \"\"\n  view:\n    input value=due type=\"week\" aria-label=\"Due\"\n";
    let field = "AppKit cannot present input type=\"week\"";
    let missing = br#"{"app":{"id":"org.example.plan","name":"Plan"},
        "host":{"macos":{"resources":[{"from":"later.txt","to":"Resources/later.txt"}]}}}"#;
    for command in [
        "exact check macos",
        "exact build macos --plan",
        "exact build macos --release --plan",
    ] {
        let (out, _) = run(command, &[("app.contract", week)]);
        assert_eq!(out.exit_code, 1, "{command}: {out:?}");
        assert_eq!(lines(&out, &[field]), [Some(4)], "{command}: {out:?}");
    }
    let source = b"type Edit = { text: string }\nsource changes() -> Edit:\n  url \"https://example.test/changes\"\ncomponent App:\n  state last = \"\"\n  resource edit = changes() as shape Edit\n  action record:\n    last = edit.text\n  view:\n    text last\n";
    let streams = br#"{"app":{"id":"org.example.plan","name":"Plan"},
        "event_streams":{"edit":{"on_event":"record"}}}"#;
    let hello = b"component App:\n  view:\n    text \"Hello\"\n";
    let streaming: Files = &[("app.contract", source), ("app.json", streams)];
    let drawn = b"component App:\n  view:\n    canvas surface=world() width=100 height=100\n";
    let world: Files = &[
        ("app.contract", drawn),
        (
            "app.json",
            br#"{"app":{"id":"org.example.plan","name":"Plan"},"worlds":{"world":"exact-game-dice"}}"#,
        ),
    ];
    let (out, _) = run("exact build macos --release --plan", world);
    assert_eq!(out.exit_code, 0, "{out:?}");
    for (flags, files, refusal) in [
        (
            "--bundle-id bad/id",
            &[("app.contract", &hello[..])][..],
            "invalid CFBundleIdentifier",
        ),
        (
            "--host-pack Pack",
            streaming,
            "event_streams needs a standalone app",
        ),
        (
            "--export-host-pack",
            streaming,
            "event_streams needs a standalone app",
        ),
        (
            "--host-pack Pack",
            world,
            "host packs need a single Core archive",
        ),
        (
            "--export-host-pack",
            world,
            "host packs need a single Core archive",
        ),
        (
            "--unsigned",
            &[("app.contract", &hello[..]), ("delivery.json", b"{}")][..],
            "delivery.json fields",
        ),
    ] {
        let command = format!("exact build macos --release --plan {flags}");
        let (out, _) = run(&command, files);
        assert_eq!(out.exit_code, 1, "{command}: {out:?}");
        assert!(
            out.findings[0].message.contains(refusal),
            "{command}: {out:?}"
        );
    }
    // A plan does not open the files that the bundle copies.
    let files: Files = &[("app.contract", hello), ("app.json", missing)];
    let (out, _) = run("exact build macos --release --plan", files);
    assert_eq!(out.exit_code, 0, "{out:?}");
}

#[test]
fn macos_reports_a_refused_app_module_at_its_line() {
    if exact_js_ts_build::Tools::resolve().is_err() {
        eprintln!("skipped: the TypeScript tools are not installed");
        return;
    }
    let source =
        b"component App:\n  resource name = greeting() as shape string\n  view:\n    text name\n";
    let greeting = "export function greeting(): string {\n  return 'Tea';\n}\n";
    let grants = format!("const host = 'a';\nexport const grants = host + 1;\n{greeting}");
    let types = greeting.replace("'Tea'", "7");
    let name = "/* éé😀 */ eval('1')";
    let admission = format!("export function greeting(): string {{\n  return {name};\n}}\n");
    let export = format!("/* one line */\n/* é */ export function extra() {{}}\n{greeting}");
    let mounted =
        "import { tea } from './lib/tea';\nexport function greeting(): string { return tea(); }\n";
    let settings = br#"{"app":{"id":"org.example.app","name":"App"},"typescript":{"sources":{"lib":"./src"}}}"#;
    let tea = admission.replace("greeting", "tea");
    let checks = ["exact check macos", "exact build macos --release --plan"];
    for (module, code, at) in [
        (&admission, "[contract-ts-admission]", "eval"),
        (&grants, "[contract-ts-grants]", "export const grants"),
        (&types, "[contract-ts-typecheck]", "return 7"),
        (&export, "[contract-ts-exports]", "extra"),
        (&mounted.to_owned(), "[contract-ts-admission]", "eval"),
    ] {
        let mut files = vec![("app.contract", &source[..]), ("app.ts", module.as_bytes())];
        let (mut file, mut text) = ("app.ts", module);
        if module == mounted {
            files.extend([("app.json", &settings[..]), ("src/tea.ts", tea.as_bytes())]);
            (file, text) = ("src/tea.ts", &tea);
        }
        for command in checks {
            let (out, _) = run(command, &files);
            assert_eq!(lines(&out, &[code]), [Some(2)], "{command}: {out:?}");
            let range = out.findings[0].range.as_ref().unwrap();
            assert_eq!(range.file, file, "{command}");
            assert!(text[range.start..].starts_with(at), "{command}: {range:?}");
        }
    }

    // Only a release has the code of a production branch.
    let branch = "declare const process: { env: { NODE_ENV: string } };\nexport function greeting(): string {\n  return process.env.NODE_ENV === 'production' ? String(eval('1')) : 'Tea';\n}\n";
    let files: Files = &[("app.contract", source), ("app.ts", branch.as_bytes())];
    let (out, _) = run("exact build macos --plan", files);
    assert_eq!(out.exit_code, 0, "{out:?}");
    let (out, _) = run("exact build macos --release --plan", files);
    let code = "[contract-ts-admission]";
    assert_eq!(lines(&out, &[code]), [Some(3)], "{out:?}");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "builds an unsigned Mac app with a Swift provider"]
fn macos_icloud_signing_input_matches_the_plan_with_a_bundle_id_override() {
    let files: Files = &[
        ("app.json", br#"{"app":{"id":"org.example.main","name":"Reader"},"packages":["local/library"],"grants":["device.icloud-documents","device.cloudkit"],"host":{"macos":{"infoPlist":{"NSUbiquitousContainers":{"iCloud.org.example.alt":{}}}}}}"#),
        ("modules/library/module.contract", b"module:\n  requires device.icloud-documents\n  requires device.cloudkit\n  async read() -> string\n"),
        ("modules/library/macos/Library.swift", br#"import ExactAppModules
import ExactModules
import CloudKit
final class LibraryModule: ExactModule {
    func read(context: CallContext, args: LocalLibrary_ReadArgs) async throws -> String { "Books" }
}
"#),
        ("app.contract", br#"use read from "local/library"
component App:
  mutation answer as shape string
  action start:
    send answer = read()
  view:
    button "Read" press=start
"#),
    ];
    let command = "exact build macos --unsigned --bundle-id org.example.alt";
    let (plan, _) = run(&format!("{command} --plan"), files);
    assert_eq!(plan.verdict, Verdict::Pass, "{:?}", plan.findings);
    let xml = plan.result["entitlements"].as_str().unwrap();
    assert_eq!(
        xml.matches("<string>iCloud.org.example.alt</string>")
            .count(),
        2,
        "{xml}"
    );
    assert!(xml.contains("<string>CloudKit</string>"), "{xml}");
    assert!(xml.contains("<string>Development</string>"), "{xml}");
    let (build, _dir) = run(command, files);
    assert_eq!(build.verdict, Verdict::Pass, "{:?}", build.findings);
    let path = build.result["entitlements_path"].as_str().unwrap();
    assert_eq!(std::fs::read_to_string(path).unwrap(), xml);
}

#[test]
fn macos_icloud_plist_must_match_the_overridden_bundle_id_or_a_named_grant() {
    let alt = "exact build macos --unsigned --bundle-id org.example.alt --plan";
    let own = "device.icloud-documents";
    let named = "device.icloud-documents iCloud.org.example.main";
    for (command, grant, container, refusal) in [
        (alt, own, "alt", None),
        (alt, own, "main", Some(named)),
        (alt, named, "main", None),
        ("exact check macos", own, "main", None),
        (
            "exact check macos",
            own,
            "alt",
            Some("iCloud.org.example.alt, which the app does not have"),
        ),
        (
            "exact build macos --unsigned --bundle-id= --plan",
            own,
            "main",
            Some("invalid CFBundleIdentifier"),
        ),
    ] {
        let container = format!("iCloud.org.example.{container}");
        let manifest = serde_json::json!({
            "app": {"id": "org.example.main", "name": "Reader"},
            "grants": [grant],
            "host": {"macos": {"infoPlist": {"NSUbiquitousContainers": {container: {}}}}}
        });
        let (outcome, _) = run(
            command,
            &[
                ("app.json", manifest.to_string().as_bytes()),
                (
                    "app.contract",
                    b"component App:\n  view:\n    text \"Books\"\n",
                ),
            ],
        );
        let Some(refusal) = refusal else {
            assert_eq!(outcome.verdict, Verdict::Pass, "{command}: {outcome:?}");
            continue;
        };
        assert_eq!(outcome.verdict, Verdict::Findings, "{command}: {outcome:?}");
        let why = &outcome.findings[0].message;
        assert!(why.contains(refusal), "{command}: {why}");
    }
}

#[test]
fn macos_check_and_release_plan_admit_implicit_borders_and_role_shadows() {
    let source = br#"component App:
  view:
    column border-top-style="solid" box-shadow="0 2px 4px CanvasText":
      text "Tea"
"#;
    for command in ["exact build macos --release --plan", "exact check macos"] {
        let (out, _) = run(command, &[("app.contract", source)]);
        assert_eq!(out.exit_code, 0, "{command}: {:?}", out.findings);
    }
}

#[test]
fn mac_store_plans_require_a_category_and_separate_signers() {
    let entry = (
        "app.contract",
        b"component App:\n  view:\n    text \"Hi\"\n".as_slice(),
    );
    let files: Files = &[
        entry,
        (
            "app.json",
            br#"{"app":{"id":"org.example.notes","name":"Notes"},"categories":["books","photo"]}"#,
        ),
    ];
    let base = "exact build macos --release --profile app-store --plan";
    let signed = format!("{base} --sign-identity private-app --provisioning-profile private-profile --installer-identity private-installer");
    let (ok, _) = run(&signed, files);
    assert_eq!(ok.result["state"], "prepared", "{ok:?}");
    assert_eq!(
        ok.result["info_plist"]["LSApplicationCategoryType"],
        "public.app-category.photography"
    );
    assert_eq!(ok.result["notarized"], false);
    assert_eq!(ok.result["permits_native_code_ota"], false);
    assert!(!serde_json::to_string(&ok).unwrap().contains("private-"));
    let (missing, _) = run(&signed, &[entry]);
    assert_eq!(missing.result["state"], "blocked");
    assert!(missing.result["blockers"][0]
        .as_str()
        .unwrap()
        .contains("categories"));
    for option in [
        "--sign-identity",
        "--installer-identity",
        "--provisioning-profile",
    ] {
        let args = signed.split_whitespace().collect::<Vec<_>>();
        let index = args.iter().position(|&s| s == option).unwrap();
        let cmd = [&args[..index], &args[index + 2..]].concat().join(" ");
        let (out, _) = run(&cmd, files);
        assert_ne!(out.result["state"], "prepared", "{cmd}");
    }
    for cmd in [
        signed.replace("--release", ""),
        signed.replace("app-store", "direct"),
        signed.replace("macos", "ios"),
        signed.replace("private-installer", "-"),
    ] {
        let (out, _) = run(&cmd, files);
        assert_eq!(out.verdict, Verdict::Usage, "{cmd}");
        assert!(!serde_json::to_string(&out).unwrap().contains("private-"));
    }
    for option in ["--dmg", "--unsigned", "--notary-profile Local"] {
        let (out, _) = run(&format!("{signed} {option}"), files);
        assert_eq!(out.verdict, Verdict::Usage, "{option}");
        let why = &out.findings[0].message;
        let flag = option.split(' ').next().unwrap();
        let named = if flag == "--notary-profile" {
            "notarization"
        } else {
            flag
        };
        assert!(why.contains(named), "{option}: {why}");
    }
}

#[test]
fn mac_store_plans_refuse_every_category_key_that_macos_reads() {
    for key in [
        "LSApplicationCategoryType",
        "LSApplicationCategoryType-macos",
    ] {
        let manifest = serde_json::json!({
            "app": {"id": "org.example.notes", "name": "Notes"},
            "categories": ["productivity"],
            "host": {"macos": {"infoPlist": {key: "public.app-category.games"}}}
        });
        let (out, _) = run(
            "exact build macos --release --profile app-store --plan --sign-identity app --provisioning-profile p --installer-identity installer",
            &[
                ("app.json", manifest.to_string().as_bytes()),
                ("app.contract", b"component App:\n  view:\n    text \"Hi\"\n"),
            ],
        );
        let blockers = out.result["blockers"].to_string();
        assert!(blockers.contains("infoPlist"), "{key}: {blockers}");
    }
}

const KEYFRAMES: &str = r#"keyframes shrink:
  to scale=0.5 color="red"

component App:
  state busy = false
  view:
    column:
      box animation=(busy ? "shrink 200ms linear" : "none")
"#;

#[test]
fn macos_keyframe_remedy_inside_a_conditional() {
    let app = KEYFRAMES.replace("      box", "      if busy:\n        box");
    let mixed = format!("{app}        text \"Lake\" filter=(busy ? \"none\" : \"blur(65px)\")\n");
    for command in ["exact check macos", "exact build macos --plan"] {
        let check = |text: &str| run(command, &[("app.contract", text.as_bytes())]).0;
        let out = check(&app);
        let key = "host.macos.keyframe-animations";
        assert_eq!(finding_sites(&out, key), [("app.contract", 9)]);
        assert_eq!(out.findings.len(), 1, "{:?}", out.findings);
        let out = check(&mixed);
        assert_eq!(finding_sites(&out, key), [("app.contract", 9)]);
        assert_eq!(
            finding_sites(&out, "regions.style-binding.computed"),
            [("app.contract", 10)]
        );
    }
}

#[test]
fn macos_keyframe_remedy_once_per_binding_in_a_build_plan() {
    let files: Files = &[("app.contract", KEYFRAMES.as_bytes())];
    for command in ["exact check macos", "exact build macos --plan"] {
        let (out, _) = run(command, files);
        let key = "host.macos.keyframe-animations";
        assert_eq!(finding_sites(&out, key), [("app.contract", 8)]);
        assert_eq!(out.findings.len(), 1, "{command}: {:?}", out.findings);
    }
}
