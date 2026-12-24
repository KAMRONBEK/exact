use exact_apple_tool::{
    build::native_views::local, build::Product, run, simulator::Simulator, strings,
};
use std::{fs, path::Path};

const ID: &str = "dev.exact.reader";

fn plan(app: &Path, host: &str, extra: &str, worlds: bool) -> exact_plan::Plan {
    let reader = super::repo_root().join("modules/packages/in-app-browser/tests/reader");
    let source = fs::read_to_string(reader.join("app.contract")).unwrap();
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&fs::read(reader.join("app.json")).unwrap()).unwrap();
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    let entry = app.join("app.contract");
    fs::write(&entry, format!("{source}{extra}")).unwrap();
    let contract::PortCompiled::Ordinary(plan, _) =
        contract::compile_path_ported_for_target(&entry, host).unwrap()
    else {
        panic!("expected an ordinary app")
    };
    if worlds {
        manifest["worlds"] = serde_json::json!({"world":"exact-game-plant-life"});
        fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    }
    plan
}

#[test]
fn reader_requires_the_matching_swift_provider() {
    use exact_module_schema::{local::apple_provider, Target};

    let path = "modules/packages/in-app-browser/swift/Browser.swift";
    for target in [Target::Ios, Target::Macos] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let plan = plan(root, target.as_str(), "", false);
        let id = plan.str(plan.modules[0].package);
        let schemas = (
            exact_pkg_media::schema,
            exact_pkg_notifications::schema,
            exact_pkg_in_app_browser::schema,
            exact_pkg_location::schema,
        );
        let select = || apple_provider(root, target, &plan, id, root, schemas);
        let refuse = || {
            let error = select()
                .err()
                .expect("accepted a mismatched provider")
                .message;
            assert!(
                error.contains("Browser.swift") && error.contains("Reinstall"),
                "{error}"
            );
        };
        let file = root.join(path);
        refuse();
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, "// stale provider").unwrap();
        refuse();
        fs::copy(super::repo_root().join(path), &file).unwrap();
        assert!(select().is_ok());
    }
}

#[test]
fn reader_requires_a_standalone_ios_provider() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for (extra, worlds, origin) in [
        ("", false, true),
        (
            "      canvas surface=world() width=40 height=32\n",
            true,
            false,
        ),
        (
            "      canvas surface=rectangle(20,\"#14954a\") width=40 height=32\n",
            false,
            false,
        ),
    ] {
        let plan = plan(app, "ios", extra, worlds);
        if !worlds && !origin {
            fs::create_dir(app.join("data")).unwrap();
            fs::write(app.join("data/Cargo.toml"), "").unwrap();
        }
        let issues = exact_apple_tool::admit_ios_plan(&plan, app, origin).unwrap_err();
        assert!(
            issues
                .iter()
                .any(|i| i.message.contains("openBrowser") && i.guidance.is_some()),
            "{issues:?}"
        );
    }
}

fn compile(host: &str, sdk_name: &str, triple: &str, out: &Path) -> Product {
    let app = tempfile::tempdir().unwrap();
    let plan = plan(app.path(), host, "", false);
    let packages = if host == "ios" {
        local::ios(&plan, app.path())
    } else {
        local::macos(&plan, app.path())
    }
    .unwrap();
    let sdk = run("xcrun", &strings(&["--sdk", sdk_name, "--show-sdk-path"])).unwrap();
    let bundle = out.join("Reader.app");
    fs::create_dir_all(&bundle).unwrap();
    let ctx = local::Build {
        out,
        cache: out,
        resources: &bundle,
        sdk: sdk.trim(),
        sdk_name,
        triple,
        has_exact_modules: false,
    };
    let links = packages.attach(&ctx, &mut vec![]).unwrap();
    assert_eq!(
        links
            .windows(2)
            .any(|pair| pair == ["-framework", "SafariServices"]),
        host == "ios",
        "{links:?}"
    );
    let executable = bundle.join("Reader");
    let tests = super::repo_root().join("modules/packages/in-app-browser/tests");
    fs::copy(tests.join("Info.plist"), bundle.join("Info.plist")).unwrap();
    let mut args = strings(&[
        "--sdk",
        sdk_name,
        "swiftc",
        "-swift-version",
        "6",
        "-parse-as-library",
        "-target",
        triple,
        "-I",
        out.to_str().unwrap(),
    ]);
    args.extend(links);
    args.push(tests.join("Reader.swift").display().to_string());
    args.extend(["-o".into(), executable.display().to_string()]);
    run("xcrun", &args).unwrap();
    Product {
        bundle,
        executable,
        identifier: ID.into(),
        executable_bytes: 0,
        bundle_bytes: 0,
        ledger: Default::default(),
    }
}

#[test]
#[ignore = "compiles and runs the generated AppKit provider"]
fn macos_browser_arguments() {
    let dir = tempfile::tempdir().unwrap();
    let product = compile("macos", "macosx", "arm64-apple-macos14.0", dir.path());
    run(product.executable.to_str().unwrap(), &[]).unwrap();
}

#[test]
#[ignore = "runs the generated Safari provider in a foreground simulator scene"]
fn ios_browser_delegate_replies_and_cancellation() -> exact_apple_tool::Result<()> {
    let out = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("reader-{}", std::process::id()));
    let product = compile(
        "ios",
        "iphonesimulator",
        "arm64-apple-ios17.0-simulator",
        &out,
    );
    let mut device = Simulator::named("in-app-browser")?;
    device.install(&product)?;
    let (report, _) = device.launch(&product, "reader.json", &[])?;
    device.delete()?;
    assert_eq!(report["result"], "passed", "{report}");
    Ok(())
}
