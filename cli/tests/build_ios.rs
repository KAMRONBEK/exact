//! End-to-end CLI tests for `exact build ios [--plan] [--unsigned]` including
//! stdout envelope purity, stderr NDJSON step events, and zero-download `--plan`
//! (`LLP 1242` D3, D4, D6).

use exact_apple_stamp::host_manifest::{sha256_hex, HostPackManifest, HOST_MANIFEST_REL_PATH};
use exact_apple_stamp::SdkTarget;
use exact_toolchain_api::{Target, TARGET};
use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

const COMMIT: &str = "cccccccccccccccccccccccccccccccccccccccc";

fn exact_bin() -> &'static str {
    env!("CARGO_BIN_EXE_exact")
}

fn make_app(dir: &Path) {
    make_app_with_domains(dir, &["applinks:example.org"]);
}

fn make_app_with_domains(dir: &Path, domains: &[&str]) {
    fs::write(
        dir.join("app.contract"),
        "component Hello\n  view\n    text \"Hello world\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("app.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "name": "Hello",
            "short_name": "Hello",
            "app": { "id": "com.exact.hello", "name": "Hello", "version": "1.2.0" },
            "host": { "ios": { "minimumOS": "17.0", "deviceFamily": ["iphone", "ipad"], "associatedDomains": domains } },
            "deploy": { "store": { "ios": "0" } }
        }))
        .unwrap(),
    )
    .unwrap();
}

/// The signer needs space for a load command before the first section and a
/// trailing `__LINKEDIT` segment for the signature.
fn macho_segment(
    name: &[u8],
    address: u64,
    offset: u64,
    filesize: u64,
    protection: u32,
    sections: u32,
) -> Vec<u8> {
    let mut segment = Vec::new();
    segment.extend(0x19u32.to_le_bytes());
    segment.extend((72 + 80 * sections).to_le_bytes());
    segment.extend(name);
    segment.resize(segment.len() + 16 - name.len(), 0);
    segment.extend(address.to_le_bytes());
    segment.extend(0x4000u64.to_le_bytes());
    segment.extend(offset.to_le_bytes());
    segment.extend(filesize.to_le_bytes());
    segment.extend(7u32.to_le_bytes());
    segment.extend(protection.to_le_bytes());
    segment.extend(sections.to_le_bytes());
    segment.extend(0u32.to_le_bytes());
    segment
}

fn host_executable(sdk: SdkTarget, signed: bool) -> Vec<u8> {
    const TEXT_OFFSET: usize = 512;
    const CODE: [u8; 4] = [0x1f, 0x20, 0x03, 0xd5];
    let code = CODE.len() * 16;
    let size = TEXT_OFFSET + code;
    let mut bytes = Vec::new();
    let platform = match sdk {
        SdkTarget::Device => 2,
        SdkTarget::Simulator => 7,
    };
    let mut commands = vec![0x32u32, 24, platform, 0, 0, 0];
    if signed {
        commands.extend([0x1d, 16, 0, 0]);
    }
    let size_of_commands = 224 + 4 * commands.len() as u32;
    for value in [
        0xfeedfacfu32,
        0x0100_000c,
        0,
        2,
        3 + u32::from(signed),
        size_of_commands,
        0,
        0,
    ] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend(macho_segment(
        b"__TEXT",
        0x1_0000_0000,
        0,
        size as u64,
        5,
        1,
    ));
    bytes.extend(b"__text");
    bytes.resize(bytes.len() + 10, 0);
    bytes.extend(b"__TEXT");
    bytes.resize(bytes.len() + 10, 0);
    bytes.extend((0x1_0000_0000u64 + TEXT_OFFSET as u64).to_le_bytes());
    bytes.extend((code as u64).to_le_bytes());
    for value in [TEXT_OFFSET as u32, 2, 0, 0, 0x8000_0400, 0, 0, 0] {
        bytes.extend(value.to_le_bytes());
    }
    bytes.extend(macho_segment(
        b"__LINKEDIT",
        0x1_0000_4000,
        size as u64,
        0,
        1,
        0,
    ));
    bytes.extend(commands.into_iter().flat_map(u32::to_le_bytes));
    bytes.resize(TEXT_OFFSET, 0);
    for _ in 0..16 {
        bytes.extend(CODE);
    }
    bytes
}

fn make_host_pack(dir: &Path, sdk: SdkTarget) {
    let exec_bytes = host_executable(sdk, false);
    let mut manifest = HostPackManifest::default_for(sdk);
    manifest.commit = COMMIT.into();
    let template = &mut manifest.hosts[0];
    let bundle_dir = dir.join(&template.bundle_dir);
    fs::create_dir_all(&bundle_dir).unwrap();
    let exec_path = bundle_dir.join(&template.executable_name);
    fs::write(&exec_path, &exec_bytes).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&exec_path, fs::Permissions::from_mode(0o755)).unwrap();
    }
    template.executable_sha256 = sha256_hex(&exec_bytes);
    template.host_bytes = exec_bytes.len() as u64;
    let path = dir.join(HOST_MANIFEST_REL_PATH);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, serde_json::to_vec_pretty(&manifest).unwrap()).unwrap();
}

#[test]
fn build_ios_plan_classifies_in_process_without_download_or_checkout() {
    let app = TempDir::new().unwrap();
    make_app(app.path());
    let output = Command::new(exact_bin())
        .current_dir(app.path())
        .env_remove("EXACT_TOOLCHAIN_ROOT")
        .env_remove("EXACT_TOOLCHAIN_ORIGIN")
        .env_remove("EXACT_REMOTE_IOS_HOST")
        .args(["build", "ios", "--plan", "--json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let env: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(env["verdict"], "pass");
    assert_eq!(env["result"]["flavor"], "development");
    assert_eq!(env["result"]["stampable"], true);
    assert_eq!(env["result"]["module_link"], false);
    let mode = match Target::parse(TARGET).unwrap() {
        Target::LinuxX64 | Target::MacArm64 => serde_json::json!("local-stamp"),
        Target::LinuxArm64 | Target::WindowsX64 | Target::WindowsArm64 => serde_json::Value::Null,
    };
    assert_eq!(env["result"].get("build_mode"), Some(&mode));
    assert_eq!(env["result"]["host"]["host_id"], "dev-device");
    assert_eq!(env["result"]["host"]["engine"], "core");
    assert!(env["result"]["entitlements"]
        .as_str()
        .unwrap()
        .contains("<key>get-task-allow</key>"));
}

#[test]
fn seeded_local_plan_requires_a_usable_host_template() {
    let app = TempDir::new().unwrap();
    let pack = TempDir::new().unwrap();
    make_app(app.path());
    make_host_pack(pack.path(), SdkTarget::Device);
    let plan = || {
        let output = Command::new(exact_bin())
            .current_dir(app.path())
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .args(["build", "ios", "--plan", "--json", "--host-pack"])
            .arg(pack.path())
            .output()
            .unwrap();
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let path = pack.path().join(HOST_MANIFEST_REL_PATH);
    let mut manifest: HostPackManifest = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let host = &mut manifest.hosts[0];
    let mut plain = host.clone();
    let mut bytes = host_executable(SdkTarget::Device, false);
    let section = 32 + 72; // mach_header_64 and segment_command_64
    bytes[section..section + 16].copy_from_slice(b"__entitlements\0\0");
    fs::write(pack.path().join(&host.bundle_dir).join("Hello"), &bytes).unwrap();
    host.executable_sha256 = sha256_hex(&bytes);
    plain.id = "clean".into();
    plain.bundle_dir = "apple/clean/Hello.app".into();
    let bundle = pack.path().join(&plain.bundle_dir);
    fs::create_dir_all(&bundle).unwrap();
    fs::write(
        bundle.join("Hello"),
        host_executable(SdkTarget::Device, false),
    )
    .unwrap();
    manifest.hosts.push(plain);
    fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    assert_eq!(plan()["result"]["host"]["host_id"], "clean");
    fs::write(bundle.join("hidden"), &bytes).unwrap();
    assert!(plan()["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("hidden"));
    assert!(!app.path().join(".exact/build").exists());
}

#[test]
fn build_ios_plan_identifies_an_invalid_toolchain_root() {
    let app = TempDir::new().unwrap();
    make_app(app.path());
    let output = Command::new(exact_bin())
        .current_dir(app.path())
        .env("EXACT_TOOLCHAIN_ROOT", app.path())
        .args(["build", "ios", "--plan", "--json"])
        .output()
        .unwrap();
    let env: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(output.status.code(), Some(3), "{env}");
    let finding = &env["findings"][0];
    assert_eq!(finding["id"], "build.host-unavailable");
    let message = finding["message"].as_str().unwrap();
    assert!(message.contains("manifest.json") && message.contains("unset EXACT_TOOLCHAIN_ROOT"));
}

#[cfg(target_os = "macos")]
#[test]
fn a_simulator_build_without_a_host_pack_names_dev_ios() {
    let app = tempfile::tempdir().unwrap();
    make_app(app.path());
    let refusal = |args: &[&str]| {
        let output = Command::new(exact_bin())
            .current_dir(app.path())
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .args(["build", "ios", "--json"])
            .args(args)
            .output()
            .unwrap();
        let envelope: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let finding = envelope["findings"][0].clone();
        assert_eq!(finding["id"], "build.stamp-refused", "{envelope}");
        finding
    };
    let dev = serde_json::json!(["exact", "dev", "ios"]);
    let simulator = refusal(&["--sdk", "simulator"]);
    assert_eq!(simulator["fixes"][0]["action"]["argv"], dev);
    assert!(simulator["message"]
        .as_str()
        .unwrap()
        .contains("exact dev ios"));
    // `exact dev ios` neither builds for a device nor repairs a pack that was named.
    for args in [
        ["--unsigned", "--sdk", "device"].as_slice(),
        &["--sdk", "simulator", "--host-pack", "missing"],
    ] {
        assert_ne!(refusal(args)["fixes"][0]["action"]["argv"], dev);
    }
}

#[test]
fn build_ios_unsigned_emits_pure_stdout_envelope_and_stderr_ndjson_events() {
    let app = TempDir::new().unwrap();
    let pack = TempDir::new().unwrap();
    let out = TempDir::new().unwrap();
    make_app(app.path());
    make_host_pack(pack.path(), SdkTarget::Device);

    let output = Command::new(exact_bin())
        .current_dir(app.path())
        .env("PATH", "")
        .env("EXACT_IOS_SIGNER", "missing-signer")
        .env_remove("EXACT_TOOLCHAIN_ROOT")
        .env_remove("EXACT_TOOLCHAIN_ORIGIN")
        .args([
            "build",
            "ios",
            "--unsigned",
            "--host-pack",
            pack.path().to_str().unwrap(),
            "--out",
            out.path().to_str().unwrap(),
            "--bundle-id",
            "com.example.stamped",
            "--version",
            "3.0.1",
            "--build-number",
            "99",
            "--json",
        ])
        .output()
        .unwrap();
    if cfg!(windows) {
        let env: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(output.status.code(), Some(3));
        assert_eq!(env["findings"][0]["id"], "build.host-unavailable");
        assert!(env["findings"][0]["message"]
            .as_str()
            .unwrap()
            .contains("macOS with Xcode"));
        assert!(output.stderr.is_empty());
        assert!(std::fs::read_dir(out.path()).unwrap().next().is_none());
        return;
    }
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    // stdout MUST be strictly one valid JSON envelope.
    let env: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(env["verdict"], "pass");
    assert_eq!(env["result"]["signed"], false);
    assert_eq!(env["result"]["distributable"], false);
    assert_eq!(env["result"]["flavor"], "development");
    let bundle = Path::new(env["result"]["bundle"].as_str().unwrap());
    let executable = &HostPackManifest::default_for(SdkTarget::Device).hosts[0].executable_name;
    assert_eq!(
        fs::read(bundle.join(executable)).unwrap(),
        host_executable(SdkTarget::Device, false)
    );
    for name in [
        "entitlements.plist",
        "product.json",
        "embedded.mobileprovision",
    ] {
        assert!(!bundle.join(name).exists(), "{name}");
    }
    let product = fs::read(env["result"]["product_path"].as_str().unwrap()).unwrap();
    let product: serde_json::Value = serde_json::from_slice(&product).unwrap();
    assert_eq!(product["signed"], false);
    let inputs = &product["signing_inputs"];
    assert_eq!(inputs["nested_code"], serde_json::json!([]));
    assert!(inputs["entitlements"]
        .get("keychain-access-groups")
        .is_none());
    assert!(Path::new(env["result"]["entitlements_path"].as_str().unwrap()).is_file());
    assert!(Path::new(env["result"]["cohort_path"].as_str().unwrap()).is_file());
    assert!(Path::new(env["result"]["build_record_path"].as_str().unwrap()).is_file());

    let events = build_events(&output.stderr);
    assert!(
        events.len() >= 8,
        "expected >= 8 start/done build.step events, got {events:?}"
    );
    assert!(events.iter().any(|e| e["step"] == "bundle-assembly"
        && e["phase"] == "done"
        && e["elapsed_ms"].is_u64()));
}

fn build_events(stderr: &[u8]) -> Vec<serde_json::Value> {
    let stderr = std::str::from_utf8(stderr).unwrap();
    let events: Vec<serde_json::Value> = stderr
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).expect("valid NDJSON event on stderr"))
        .collect();
    assert!(events.iter().all(|e| e["event"] == "build.step"));
    events
}

#[test]
fn build_ios_release_unsigned_is_always_refused() {
    let app = TempDir::new().unwrap();
    make_app(app.path());
    let output = Command::new(exact_bin())
        .current_dir(app.path())
        .args(["build", "ios", "--release", "--unsigned", "--json"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let env: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(env["verdict"], "findings");
    assert_eq!(
        env["findings"][0]["id"],
        "build.release-requires-catalogue-link"
    );
}

fn clipboard_app() -> TempDir {
    let app = TempDir::new().unwrap();
    let settings = serde_json::json!({
        "app": {"name":"Diary", "id":"org.example.diary", "version":"2.3.4", "buildNumber":"17"},
        "grants": ["clipboard.write"],
        "protocol_handlers": [{"protocol":"diary","url":"/open?source=%s"}],
        "host": {"ios": {"associatedDomains":["applinks:example.org"]}}
    });
    fs::write(app.path().join("app.json"), settings.to_string()).unwrap();
    fs::write(
        app.path().join("app.contract"),
        r#"routes nav:
  home "/"
  open "/open" ?source: string = ""
component App:
  action copy:
    copyText("Diary")
  view:
    button "Copy" press=copy
"#,
    )
    .unwrap();
    app
}

#[test]
fn seeded_clipboard_link_requires_the_grant_and_a_supported_plan() {
    let app = clipboard_app();
    let plan = |sdk| {
        let args = format!("build ios --sdk {sdk} --plan");
        mobile(app.path(), &args, false)["result"].take()
    };
    for sdk in ["simulator", "device"] {
        let result = plan(sdk);
        assert_eq!(result["stampable"], false);
        assert_eq!(result["module_link"], true, "{result}");
        assert_eq!(result["grants"], serde_json::json!(["clipboard.write"]));
    }
    let modules = app.path().join("modules");
    fs::create_dir_all(modules.join("undeclared")).unwrap();
    assert_eq!(plan("simulator")["module_link"], false);
    fs::remove_dir_all(modules).unwrap();
    let manifest = app.path().join("app.json");
    let mut settings: serde_json::Value =
        serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
    settings["grants"] = serde_json::json!([]);
    fs::write(manifest, settings.to_string()).unwrap();
    let refused = plan("simulator");
    assert_eq!(refused["module_link"], false);
    assert!(refused["native_reasons"]
        .as_array()
        .unwrap()
        .iter()
        .any(|reason| reason["kind"] == "clipboard_writer_invalid"));
}

#[test]
fn release_plan_derives_metadata_without_opening_a_development_pack() {
    let app = clipboard_app();
    let plan = |extra: &[&str]| {
        let output = Command::new(exact_bin())
            .current_dir(app.path())
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .args([
                "build",
                "ios",
                "--release",
                "--plan",
                "--json",
                "--host-pack",
                "missing",
            ])
            .args(extra)
            .output()
            .unwrap();
        serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
    };
    let env = plan(&[]);
    assert_eq!(env["verdict"], "pass", "{env}");
    let result = &env["result"];
    assert_eq!(result["stampable"], false);
    assert_eq!(result["distributable"], false);
    assert_eq!(
        result["native_reasons"][0]["kind"],
        "release_requires_catalogue_link"
    );
    assert_eq!(result["native_reasons"].as_array().unwrap().len(), 1);
    assert_eq!(result["grants"], serde_json::json!(["clipboard.write"]));
    assert_eq!(result.get("host"), Some(&serde_json::Value::Null));
    assert_eq!(result.get("symbol_archive"), Some(&serde_json::Value::Null));
    let entitlements = result["entitlements"].as_str().unwrap();
    assert!(entitlements.contains("<string>applinks:example.org</string>"));
    assert!(!entitlements.contains("get-task-allow"));
    let invalid = plan(&["--version", "broken"]);
    assert_eq!(invalid["verdict"], "findings");
    assert!(invalid["findings"][0]["message"]
        .as_str()
        .unwrap()
        .contains("CFBundleShortVersionString"));
}

fn mobile(app: &Path, args: &str, sdk: bool) -> serde_json::Value {
    mobile_with_text(app, args, sdk).0
}

fn mobile_with_text(app: &Path, args: &str, sdk: bool) -> (serde_json::Value, String) {
    let mut command = Command::new(exact_bin());
    command
        .current_dir(app)
        .env("HOME", app)
        .env("EXACT_TS_TOOLS_DIR", app)
        .env_remove("EXACT_TEST_ACTOR_START")
        .env("PATH", "")
        .env_remove("EXACT_TOOLCHAIN_ROOT")
        .env("EXACT_TOOLCHAIN_ORIGIN", "http://127.0.0.1:1")
        .env_remove("EXACT_REMOTE_IOS_HOST")
        .env_remove("ANDROID_SDK_ROOT")
        .env_remove("ANDROID_HOME")
        .args(args.split_whitespace());
    if sdk {
        command.env("ANDROID_HOME", app);
    }
    let plain = command.output().unwrap();
    let out = command.arg("--json").output().unwrap();
    assert_eq!(plain.status.code(), out.status.code());
    let env: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(
        out.status.code().unwrap(),
        env["exit_code"],
        "{args}: {env}"
    );
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&plain.stdout),
        String::from_utf8_lossy(&plain.stderr)
    );
    assert!(!text.contains("exact-symbols-"), "{text}");
    if env["result"]["state"] == "blocked" {
        assert!(text.contains("blocked"), "{text}");
    }
    assert_eq!(env["artifacts"], serde_json::json!([]), "{args}: {env}");
    assert!(!app.join(".exact").exists());
    assert!(!app.join("output").exists());
    (env, text)
}

#[cfg(windows)]
#[test]
fn windows_remote_ios_requires_a_worker() {
    let app = TempDir::new().unwrap();
    make_app(app.path());
    let run = |host: &str, args: &str| {
        let output = Command::new(exact_bin())
            .current_dir(app.path())
            .env("EXACT_REMOTE_IOS_HOST", host)
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .env("PATH", "")
            .args(args.split_whitespace())
            .arg("--json")
            .output()
            .unwrap();
        let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["exit_code"], output.status.code().unwrap());
        assert_eq!(report["artifacts"], serde_json::json!([]));
        assert!(!app.path().join(".exact").exists());
        report
    };
    let host = "unprobed.invalid";
    let setup = run(host, "setup --check");
    assert_eq!(setup["result"]["targets"]["ios"]["ready"], false, "{setup}");
    assert!(run("  ", "build ios --plan")["result"]["build_mode"].is_null());
    let plan = run(host, "build ios --plan");
    assert_eq!(
        plan["result"]["blockers"][0],
        setup["result"]["targets"]["ios"]["remedy"]
    );
    assert_eq!(plan["result"]["build_mode"], "remote-prebuilt-ios-host");
    assert_eq!(plan["result"]["state"], "blocked");
    let signed = run(host, "build ios --sdk device --profile app-drop");
    assert_eq!(
        signed["findings"][0]["message"],
        plan["result"]["blockers"][0]
    );
    let inspect = "exact build ios --plan --json --sdk device --profile app-drop";
    assert_eq!(
        signed["findings"][0]["fixes"][0]["action"]["argv"],
        serde_json::json!(inspect.split_whitespace().collect::<Vec<_>>())
    );
    let release = run("", "build ios --release --plan");
    assert!(
        release["result"]["blockers"]
            .as_array()
            .unwrap()
            .contains(&plan["result"]["blockers"][0]),
        "{release}"
    );
    let refused = run(host, "build ios --unsigned");
    assert_eq!(refused["findings"][0]["id"], "build.host-unavailable");
    assert_eq!(
        refused["findings"][0]["message"],
        plan["result"]["blockers"][0]
    );
    let direct = run(host, "build ios --release --profile direct --plan");
    assert_eq!(direct["result"]["state"], "blocked");
    assert!(
        direct["result"]["blockers"][0]
            .as_str()
            .unwrap()
            .contains("macOS with Xcode"),
        "{direct}"
    );
}

fn ios_destination(app_id: &str) -> serde_json::Value {
    serde_json::json!({
        "appId":app_id,"ascAppId":"123456","appleTeamId":"ABCDEFGHIJ",
        "projectId":"11111111-1111-4111-8111-111111111111","slug":"hello",
        "profileUUID":"22222222-2222-4222-8222-222222222222","certificateSHA256":"a".repeat(64),
    })
}

#[cfg(unix)]
#[path = "build_ios/app_drop.rs"]
mod app_drop;
#[path = "build_ios/archive.rs"]
mod archive;

#[test]
fn app_drop_release_points_native_previews_to_the_payload_guide() {
    let app = TempDir::new().unwrap();
    make_app(app.path());
    fs::write(app.path().join("delivery.json"), "{}").unwrap();
    let preview = mobile(app.path(), "build ios --profile app-drop --plan", false);
    assert_eq!(preview["result"]["stampable"], false);
    let release = mobile(app.path(), "build ios --profile app-drop --release", false);
    let finding = &release["findings"][0];
    assert_eq!(finding["id"], "build.release-requires-catalogue-link");
    let message = finding["message"].as_str().unwrap();
    assert!(message.contains("toolchain/guides/store.md"), "{message}");
    assert!(message.contains("ios-payload"), "{message}");
}

#[test]
fn mobile_plans_admit_the_source_without_running_a_builder() {
    let dir = TempDir::new().unwrap();
    let app = dir.path();
    make_app(app);
    for (host, profile, format) in [
        ("ios", "app-store", "ipa"),
        ("android", "play", "aab"),
        ("android", "direct", "apk"),
    ] {
        let cmd = format!("build {host} --release --profile {profile} --plan --out output");
        let env = mobile(app, &cmd, false);
        assert_eq!(env["verdict"], "pass", "{cmd}: {env}");
        let r = &env["result"];
        assert_eq!(r["state"], "blocked");
        assert_eq!(r["format"], format);
        assert_eq!(r["distributable"], false);
        assert!(r["blockers"].as_array().unwrap().len() >= 1);
        assert!(r["symbol_archive"].is_null());
        if profile == "app-store" || profile == "play" {
            let refusal = mobile(
                app,
                &format!("build {host} --release --profile {profile} --out output"),
                false,
            );
            let finding = &refusal["findings"][0];
            assert_eq!(finding["id"], "build.producer-unavailable", "{refusal}");
            assert_eq!(finding["message"], r["blockers"][0]);
            let repair = format!("exact build {host} --plan --json --release --profile {profile}");
            let argv: Vec<_> = repair.split_whitespace().collect();
            assert_eq!(
                finding["fixes"][0]["action"]["argv"],
                serde_json::json!(argv)
            );
            if host == "ios" {
                assert!(finding["message"]
                    .as_str()
                    .unwrap()
                    .contains("prepared device archive"));
            }
        }
    }
    let device = mobile(app, "build ios --profile app-drop --plan", false);
    assert_eq!(device["verdict"], "pass", "{device}");
    assert_eq!(device["result"]["profile"], "app-drop");
    assert_eq!(device["result"]["distributable"], false);
    let apk = mobile(app, "build android --profile app-drop --plan", true);
    assert_eq!(apk["verdict"], "pass", "{apk}");
    assert_eq!(apk["result"]["profile"], "app-drop");
    assert_eq!(apk["result"]["format"], "apk");
    assert_eq!(apk["result"]["distributable"], false);
    for args in [
        "ios --profile app-drop --sdk simulator",
        "ios --release --profile play",
        "android --release --profile app-store",
        "ios --profile app-store",
        "android --profile play",
        "ios --release --sdk simulator",
        "android --release --sdk device",
        "android --release --profile typo",
    ] {
        let env = mobile(app, &format!("build {args} --plan"), true);
        assert_ne!(env["verdict"], "pass", "{args}");
        assert_ne!(env["exit_code"], 4);
    }
    fs::write(
        app.join("app.contract"),
        "component Bad:\n  view:\n    text missingName\n",
    )
    .unwrap();
    for host in ["ios", "android"] {
        let check = mobile(app, &format!("check {host} app.contract"), false);
        assert_ne!(check["verdict"], "pass");
        for mode in ["--release --plan", "--release"] {
            let env = mobile(app, &format!("build {host} {mode}"), false);
            assert_eq!(env["findings"], check["findings"]);
        }
    }
}

#[path = "../../apple/stamp/tests/stamp_tests/admission.rs"]
mod admission;

#[test]
fn seeded_catalogue_and_stamper_agree_on_every_template_row() {
    admission::check(|_| true);
}

#[path = "build_ios/controls.rs"]
mod controls;

#[path = "build_ios/data_actor.rs"]
mod data_actor;
#[cfg(target_os = "macos")]
#[path = "build_ios/dev.rs"]
mod dev;

#[path = "build_ios/protocol.rs"]
mod protocol;
#[path = "build_ios/refused.rs"]
mod refused;
#[path = "build_ios/release.rs"]
mod release;

#[cfg(target_os = "macos")]
#[path = "build_ios/icons.rs"]
mod icons;

#[path = "build_ios/share_hosts.rs"]
mod share_hosts;
#[path = "build_ios/signing.rs"]
mod signing;
#[path = "build_ios/standalone.rs"]
mod standalone;

#[test]
#[cfg(not(windows))]
fn only_a_successful_stamp_warns_about_a_missing_split_presenter() {
    let app = TempDir::new().unwrap();
    let pack = TempDir::new().unwrap();
    make_app(app.path());
    make_host_pack(pack.path(), SdkTarget::Device);
    let path = pack.path().join(HOST_MANIFEST_REL_PATH);
    let mut manifest: HostPackManifest = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    manifest.hosts[0].split_presenter = false;
    fs::write(path, serde_json::to_vec(&manifest).unwrap()).unwrap();
    let split = include_str!("fixtures/split.contract");
    for (plan, reader) in [(true, false), (false, true), (false, false)] {
        let source = if reader {
            split.replace(
                r#"text "Detail""#,
                r#"text `${splitCollapsed(nav, "home")}`"#,
            )
        } else {
            split.to_owned()
        };
        fs::write(app.path().join("app.contract"), source).unwrap();
        let output = Command::new(exact_bin())
            .current_dir(app.path())
            .env_remove("EXACT_TOOLCHAIN_ROOT")
            .args([
                "build",
                "ios",
                "--json",
                if plan { "--plan" } else { "--unsigned" },
                "--host-pack",
            ])
            .arg(pack.path())
            .output()
            .unwrap();
        let log = String::from_utf8(output.stderr).unwrap();
        let result = String::from_utf8(output.stdout).unwrap();
        assert_eq!(output.status.success(), !reader, "{result} {log}");
        if reader {
            assert!(result.contains("splitCollapsed"), "{result}");
        }
        assert_eq!(log.contains("pack-dev-device"), !plan && !reader, "{log}");
    }
}

#[test]
fn ios_app_groups_follow_the_planned_bundle_id() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    make_app(dir);
    let mut manifest = serde_json::json!({
        "app":{"id":"org.example.editor","name":"Editor"},
        "host":{"ios":{"minimumOS":"17.0","appGroups":["group.example.editor"]}}
    });
    let write = |doc: &serde_json::Value| fs::write(dir.join("app.json"), doc.to_string()).unwrap();
    write(&manifest);
    let (plan, text) =
        mobile_with_text(dir, "build ios --plan --bundle-id org.example.other", false);
    assert_eq!(
        plan["result"]["app_groups"],
        serde_json::json!({"org.example.other":["group.example.editor"]}),
        "{plan}"
    );
    assert!(
        text.lines()
            .any(|line| line == "App Groups for org.example.other  group.example.editor"),
        "{text}"
    );

    for (file, component) in [("app.contract", "Editor"), ("watch.contract", "Wrist")] {
        let source = format!(
            "component {component}:\n  state count = 0 persist\n  view:\n    text `${{count}}`\n"
        );
        fs::write(dir.join(file), source).unwrap();
    }
    manifest["watch"] = serde_json::json!({
        "source":"watch.contract","component":"Wrist","bundleIdSuffix":"wrist",
        "sync":{"state":["count"]}
    });
    write(&manifest);
    for args in [
        "check ios",
        "build ios --plan",
        "build ios --release --plan --profile app-store",
    ] {
        let (report, text) = mobile_with_text(dir, args, false);
        assert_eq!(
            report["result"]["app_groups"],
            serde_json::json!({
                "org.example.editor":["group.example.editor"], "org.example.editor.wrist":[]
            }),
            "{args}: {report}"
        );
        let watch = &report["result"]["bundle_requirements"]["org.example.editor.wrist"];
        assert_eq!(
            watch["info_plist"]["WKCompanionAppBundleIdentifier"],
            "org.example.editor"
        );
        assert_eq!(watch["grants"], serde_json::json!(["storage.persist"]));
        assert_eq!(watch["info_plist"]["ExactSend"], serde_json::json!([]));
        assert_eq!(
            watch["info_plist"]["ExactReceive"],
            serde_json::json!(["count"])
        );
        assert_eq!(watch["info_plist"]["ExactApp"], "org.example.editor");
        let lines: Vec<_> = text
            .lines()
            .filter(|line| line.starts_with("App Groups for "))
            .collect();
        assert_eq!(
            lines,
            [
                "App Groups for org.example.editor  group.example.editor",
                "App Groups for org.example.editor.wrist  none"
            ],
            "{args}: {text}"
        );
    }
}

#[test]
fn ios_app_groups_start_on_the_first_line_with_a_warning() {
    let app = TempDir::new().unwrap();
    make_app(app.path());
    fs::write(
        app.path().join("app.json"),
        r#"{
        "app":{"id":"org.example.editor","name":"Editor"},
        "host":{"ios":{"minimumOS":"17.0","appGroups":["group.example.editor"]}},
        "file_handlers":[{"action":"/read","accept":{"application/epub+zip":[".epub"]}}]
    }"#,
    )
    .unwrap();
    let (report, text) = mobile_with_text(app.path(), "check ios", false);
    assert_eq!(report["findings"][0]["id"], "check.warning", "{report}");
    assert!(
        text.starts_with("App Groups for org.example.editor  group.example.editor"),
        "{text:?}"
    );
}

#[test]
fn standalone_plans_distinguish_the_app_and_widget_plists() {
    use serde_json::json;
    let app = TempDir::new().unwrap();
    let root = app.path();
    fs::write(
        root.join("app.forma"),
        "forma probe\n\ntheme\n  AccentColor = light-dark(#c8102e, #ff453a)\n",
    )
    .unwrap();
    fs::write(
        root.join("app.contract"),
        r#"type Sample = { phase: number }
type Entry = { date: number, props: Sample }
component App:
  state n = 0
  derive samples = [Entry(date=0, props=Sample(phase=n))]
  action tick:
    n = n + 1
  task t mount:
    every(frame, tick)
  view:
    text `${n}`

component Clock:
  props:
    phase: number
  view:
    text `${phase}`
"#,
    )
    .unwrap();
    let mut manifest = json!({
        "app":{"id":"org.example.clock","name":"Clock"},
        "widgets":[{"kind":"clock","title":"Clock","families":["systemSmall"],
            "component":"Clock","props":"Sample","refresh":"samples","preview":{"phase":12}}]
    });
    for (minimum, widget) in [
        (None, "17.0"),
        (Some("16.0"), "17.0"),
        (Some("18.2"), "18.2"),
    ] {
        if let Some(version) = minimum {
            manifest["host"]["ios"]["minimumOS"] = version.into();
        }
        fs::write(root.join("app.json"), manifest.to_string()).unwrap();
        for command in [
            "check ios",
            "build ios --sdk simulator --plan",
            "build ios --release --unsigned --plan",
        ] {
            let out = mobile(root, command, false);
            assert_eq!(out["exit_code"], 0, "{command}: {out}");
            let rows = &out["result"]["bundle_requirements"];
            let phone = &rows["org.example.clock"]["info_plist"];
            let extension = &rows["org.example.clock.widgets"]["info_plist"];
            assert_eq!(
                phone["MinimumOSVersion"],
                minimum.unwrap_or("16.0"),
                "{command}: {phone}"
            );
            assert_eq!(
                extension["MinimumOSVersion"], widget,
                "{command}: {extension}"
            );
            assert_eq!(phone["CADisableMinimumFrameDurationOnPhone"], true);
            assert_eq!(
                phone["ExactAccentColor"],
                json!([0xc8102eff_u32, 0xff453aff_u32])
            );
            assert!(extension.get("ExactAccentColor").is_none());
            assert!(extension
                .get("CADisableMinimumFrameDurationOnPhone")
                .is_none());
        }
    }
}

#[test]
fn ios_app_groups_include_only_a_selected_alarm_countdown() {
    use serde_json::json;
    let app = TempDir::new().unwrap();
    let root = app.path();
    make_host_pack(&root.join("pack"), SdkTarget::Device);
    make_app(root);
    let doc = json!({
        "app":{"id":"org.example.practice","name":"Practice Timer"},
        "packages":["local/alarms"], "grants":["device.alarms"],
        "host":{"ios":{"appGroups":["group.org.example.practice"]}},
        "apple":{"permissions":{"NSAlarmKitUsageDescription":"Ring when practice ends."}}
    });
    for (path, source) in exact_module_schema::local::install::files("alarms").unwrap() {
        let dest = root.join("modules/alarms").join(path);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(dest, source).unwrap();
    }
    fs::write(root.join("app.json"), doc.to_string()).unwrap();
    let check = "check ios --sdk device";
    let widget = "org.example.practice.widgets";
    assert!(mobile(root, check, false)["result"]["app_groups"]
        .get(widget)
        .is_none());
    fs::write(
        root.join("app.contract"),
        r#"use scheduleAlarm from "local/alarms"
component Practice:
  action start:
    scheduleAlarm(tag="practice", title="Practice", duration=60000, snooze=60000)
  view:
    button "Start" press=start
"#,
    )
    .unwrap();
    let mut expected = None;
    for args in [
        check,
        "check ios --host-pack pack",
        "check ios --sdk device --host-pack pack",
        "build ios --sdk device --unsigned --plan --host-pack pack --allow-unpinned-host-pack",
    ] {
        let report = mobile(root, args, false);
        assert_eq!(
            report["result"]["app_groups"][widget],
            json!([]),
            "{report}"
        );
        let rows = &report["result"]["bundle_requirements"];
        assert_eq!(rows, expected.get_or_insert_with(|| rows.clone()), "{args}");
        let phone = &rows["org.example.practice"];
        assert_eq!(
            phone["info_plist"]["NSAlarmKitUsageDescription"],
            "Ring when practice ends."
        );
        assert_eq!(phone["info_plist"]["ExactAlarmCountdown"], true);
        if args.starts_with("build") {
            assert_eq!(report["result"]["module_link"], true, "{report}");
        }
        assert_eq!(
            phone["info_plist"]["CFBundleExecutable"], "PracticeTimer",
            "{args}"
        );
        assert_eq!(phone["info_plist"]["MinimumOSVersion"], "17.0", "{args}");
        assert!(phone["grants"]
            .as_array()
            .unwrap()
            .contains(&json!("device.alarms")));
        assert_eq!(rows[widget]["grants"], json!([]));
        assert!(rows[widget]["entitlements"]
            .get("keychain-access-groups")
            .is_none());
    }
    let module = root.join("modules/alarms/module.contract");
    let source = fs::read_to_string(&module).unwrap();
    fs::write(
        module,
        source.replace(
            "module:",
            "module:\n  requires group:group.org.example.practice/",
        ),
    )
    .unwrap();
    let mut doc = doc;
    doc["grants"] = json!(["device.alarms", "group:group.org.example.practice/"]);
    doc["host"]["ios"]["appGroups"] = json!([{
        "id":"group.org.example.practice","module":"local/alarms","extensions":[widget]
    }]);
    fs::write(root.join("app.json"), doc.to_string()).unwrap();
    let refused = mobile(root, check, false);
    assert_ne!(refused["exit_code"], 0);
    assert!(
        refused["findings"].to_string().contains(widget),
        "{refused}"
    );
}

fn module_group_moves_between_extensions(dir: &Path, mut manifest: serde_json::Value) {
    use serde_json::json;
    let group = "group.example.editor";
    let grant = "group:group.example.editor/";
    let app = "org.example.editor";
    let widget = "org.example.editor.widgets";
    let keyboard = "org.example.editor.keyboard";
    manifest["grants"] = json!([grant]);
    manifest["packages"] = json!(["local/group-storage"]);
    for (path, source) in exact_module_schema::local::install::group_files(&manifest).unwrap() {
        let dest = dir.join("modules/group-storage").join(path);
        fs::create_dir_all(dest.parent().unwrap()).unwrap();
        fs::write(dest, source).unwrap();
    }
    fs::write(
        dir.join("app.contract"),
        r#"use writeText from "local/group-storage"
component App:
  mutation saved as shape bool
  action save:
    send saved = writeText(name="goal", value="405")
  view:
    button "Save" press=save
"#,
    )
    .unwrap();
    manifest["host"]["ios"]["associatedDomains"] = json!(["applinks:example.org"]);
    manifest["host"]["ios"]["infoPlist"] = json!({"EditorMode":"local"});
    let select = |extension| {
        let mut doc = manifest.clone();
        doc["host"]["ios"]["appGroups"] = json!([{
            "id":group, "module":"local/group-storage", "extensions":[extension]
        }]);
        fs::write(dir.join("app.json"), doc.to_string()).unwrap();
    };
    let mut previous = None;
    for extension in [widget, keyboard] {
        select(extension);
        for args in [
            "check ios --sdk device",
            "build ios --sdk device --unsigned --plan",
        ] {
            let (report, text) = mobile_with_text(dir, args, false);
            assert_eq!(report["exit_code"], 0, "{args}: {report}");
            let rows = &report["result"]["bundle_requirements"];
            assert_eq!(rows.as_object().unwrap().len(), 3);
            assert_eq!(rows[app]["info_plist"]["EditorMode"], "local");
            assert_eq!(
                rows[app]["entitlements"]["com.apple.developer.associated-domains"],
                json!(["applinks:example.org"])
            );
            assert_eq!(
                rows[keyboard]["info_plist"]["NSExtension"]["NSExtensionPointIdentifier"],
                "com.apple.keyboard-service"
            );
            assert_eq!(
                rows[widget]["info_plist"]["NSExtension"]["NSExtensionPointIdentifier"],
                "com.apple.widgetkit-extension"
            );
            for id in [app, widget, keyboard] {
                let shared = id == app || id == extension;
                let row = &rows[id];
                assert_eq!(
                    row["grants"].as_array().unwrap().contains(&json!(grant)),
                    shared
                );
                assert_eq!(
                    row["entitlements"]["com.apple.security.application-groups"],
                    if shared { json!([group]) } else { json!(null) }
                );
                assert_eq!(
                    report["result"]["app_groups"][id],
                    if shared { json!([group]) } else { json!([]) }
                );
                if id != app {
                    assert!(row["info_plist"].get("EditorMode").is_none());
                    assert!(row["entitlements"]
                        .get("com.apple.developer.associated-domains")
                        .is_none());
                }
            }
            assert!(
                text.contains(grant)
                    && text.contains("EditorMode")
                    && text.contains("com.apple.developer.associated-domains"),
                "{text}"
            );
            if let Some((prior, before)) = previous.replace((extension, rows.clone())) {
                let changed: Vec<_> = [app, widget, keyboard]
                    .into_iter()
                    .filter(|id| rows[*id] != before[*id])
                    .collect();
                if prior == extension {
                    assert!(changed.is_empty(), "{changed:?}");
                } else {
                    assert_eq!(changed, [widget, keyboard]);
                }
            }
        }
    }
    select("org.example.editor.missing");
    for args in [
        "check ios --sdk device",
        "build ios --sdk device --unsigned --plan",
    ] {
        let refused = mobile(dir, args, false);
        assert_ne!(refused["exit_code"], 0);
        assert!(
            refused["findings"]
                .to_string()
                .contains("org.example.editor.missing"),
            "{refused}"
        );
    }
    select(keyboard);
    let path = dir.join("app.json");
    let mut doc: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    let refuses = |doc: &serde_json::Value, reason: &str| {
        fs::write(&path, doc.to_string()).unwrap();
        let refused = mobile(dir, "check ios --sdk device", false);
        assert_ne!(refused["exit_code"], 0);
        assert!(
            refused["findings"].to_string().contains(reason),
            "{refused}"
        );
    };
    doc["host"]["ios"]["appGroups"][0]["module"] = json!("local/missing");
    refuses(&doc, "local/missing");
    doc["host"]["ios"]["appGroups"][0]["module"] = json!("local/group-storage");
    doc["grants"] = json!([]);
    refuses(&doc, grant);
    let watch = "org.example.editor.wrist";
    doc["grants"] = json!([grant]);
    doc["host"]["ios"]["appGroups"][0]["extensions"] = json!([watch]);
    doc["watch"] = json!({"source":"watch.contract","component":"Wrist","bundleIdSuffix":"wrist"});
    fs::write(
        dir.join("watch.contract"),
        "component Wrist:\n  view:\n    text \"Notes\"\n",
    )
    .unwrap();
    fs::write(&path, doc.to_string()).unwrap();
    for args in [
        "build ios --sdk device --unsigned --plan",
        "build ios --sdk device --unsigned",
    ] {
        let refused = mobile(dir, args, false);
        assert_ne!(refused["exit_code"], 0);
        let reason = refused["findings"].to_string();
        assert!(
            reason.contains(watch) && reason.contains(group),
            "{refused}"
        );
    }
}

#[test]
fn release_plans_keep_the_linked_push_entitlements() {
    use serde_json::json;
    let app = TempDir::new().unwrap();
    let dir = app.path();
    let id = "dev.exact.fast";
    let run = |args| {
        let output = mobile(dir, args, false);
        assert_eq!(output["exit_code"], 0, "{args}: {output}");
        output["result"]["bundle_requirements"].clone()
    };
    for activities in [false, true] {
        let mut doc = json!({"app":{"id":id,"name":"Fast"}});
        let source = if activities {
            doc["live_activities"] = json!([{
                "kind":"fast", "state":"Fast","component":"Clock",
                "push":true,"frequent":true,"preview":{"left":3}
            }]);
            r#"type Facts = { pushToStartToken: string? }
type Fast = { left: number }
component App:
  resource facts = exactActivities() as shape Facts
  view:
    text `${facts.pushToStartToken ?? ""}`
component Clock:
  props:
    left: number
  view:
    view slot="lockScreen":
      text `${left}`
    view slot="compactLeading":
      text `${left}`
    view slot="compactTrailing":
      text `${left}`
    view slot="minimal":
      text `${left}`
    view slot="expanded":
      view slot="leading":
        text `${left}`
      view slot="trailing":
        text `${left}`
      view slot="center":
        text `${left}`
      view slot="bottom":
        text `${left}`
"#
        } else {
            doc["packages"] = json!(["@exact/notifications"]);
            doc["grants"] = json!(["notifications.push"]);
            r#"use PushSubscription, subscribePush from "@exact/notifications"
component App:
  mutation token as shape PushSubscription
  action enable:
    send token = subscribePush()
  view:
    button "Enable" press=enable
"#
        };
        fs::write(dir.join("app.json"), doc.to_string()).unwrap();
        fs::write(dir.join("app.contract"), source).unwrap();
        let checked = run("check ios --sdk device --release");
        assert_eq!(checked[id]["entitlements"]["aps-environment"], "production");
        if activities {
            assert_eq!(checked[id]["info_plist"]["NSSupportsLiveActivities"], true);
            assert_eq!(
                checked[id]["info_plist"]["NSSupportsLiveActivitiesFrequentUpdates"],
                true
            );
        }
        assert_eq!(
            run("build ios --release --plan --profile app-store"),
            checked
        );
    }
}

#[test]
fn watch_secrets_need_typescript_tools_to_verify_grants() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    fs::write(
        dir.join("app.json"),
        r#"{"app":{"id":"org.example.codes","name":"Codes"},
        "watch":{"source":"watch.contract","component":"Codes","sync":{"secrets":["totp.entries"]}}}"#,
    ).unwrap();
    fs::write(
        dir.join("app.contract"),
        r#"component Codes:
  mutation reply as shape string
  action add:
    send reply = keep()
  view:
    button("Add", press=add)
"#,
    )
    .unwrap();
    fs::write(
        dir.join("app.ts"),
        r#"export const grants = "secret.keep totp.entries"
export function keep(): string { return "" }"#,
    )
    .unwrap();
    fs::write(
        dir.join("watch.contract"),
        "component Codes\n  view\n    text \"Codes\"\n",
    )
    .unwrap();
    let tools = TempDir::new().unwrap();
    let out = Command::new(exact_bin())
        .current_dir(dir)
        .env("EXACT_TS_TOOLS_DIR", tools.path())
        .args(["check", "ios", "--json"])
        .output()
        .unwrap();
    let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let findings = report["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 2, "{report}");
    assert!(
        findings[0]["message"]
            .as_str()
            .unwrap()
            .contains("Skipped compiling app.ts"),
        "{report}"
    );
    let error = findings[1]["message"].as_str().unwrap();
    assert!(
        error.contains("watch.sync.secrets")
            && error.contains("TypeScript tools")
            && !error.contains("does not keep"),
        "{error}"
    );
    let dev = mobile(dir, "dev ios --once", false);
    assert_eq!(
        dev["findings"][0]["message"],
        contract::Manifest::WATCH_SECRETS_UNAVAILABLE,
        "{dev}"
    );
}

#[test]
fn unknown_watch_sync_key_lists_the_supported_keys() {
    let app = TempDir::new().unwrap();
    let dir = app.path();
    make_app(dir);
    let file = dir.join("app.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    manifest["watch"] = serde_json::json!({
        "source":"watch.contract", "component":"Hello", "sync":{"other":["a"]}
    });
    fs::write(file, manifest.to_string()).unwrap();
    let report = mobile(dir, "check ios", false);
    let message = report["findings"][0]["message"].as_str().unwrap();
    for key in ["other", "state", "watchState", "secrets"] {
        assert!(message.contains(key), "{message}");
    }
}
