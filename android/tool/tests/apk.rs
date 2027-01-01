//! The Hello linker and its Cargo wrapper require Unix. Windows builds the reference APK separately.
#![cfg(unix)]

// Share the private build and verification paths with the library.
include!("../src/tool.rs");
#[path = "fixtures/delivery.rs"]
mod delivery_fixture;
#[path = "fixtures/modules.rs"]
mod modules_fixture;

#[path = "fixtures/probe_schedule.rs"]
mod probe_schedule;

use std::{fs, path::PathBuf, time::Instant};

const CHECKED_ROUTER: &str = "exact_core_engine::routing::checked";
const FORMATTING: &str = "exact_core_eval::format";
/// Both Hello products link only the fixed text session.
const REFUSED: [&str; 14] = [
    "gimli::",
    "exact_core_plan::kinds::",
    "exact_core_plan::inspection::selected::",
    "exact_canvas::",
    "exact_vector::",
    "cssparser::",
    "exact_motion::",
    "url::",
    "libm::",
    "exact_core_plan::mounts::",
    "exact_core_plan::regions::",
    "exact_core::style_ir::tokens::",
    "exact_plan::generated::Plan>::validate_base_semantics_in",
    "exact_core::scene_names::NodeNumbers>::remember_offsets",
];
/// Delivery parses the signed bootstrap.
const PLAIN_ONLY: [&str; 1] = ["serde_json::"];

fn namespace_token(name: &str, namespace: &str) -> bool {
    name.match_indices(namespace)
        .any(|(index, _)| !name[..index].ends_with(|ch: char| ch == '_' || ch.is_alphanumeric()))
}

fn refuse_symbols(symbols: &str, prefixes: &[&str]) -> Result<()> {
    let names = symbols
        .lines()
        .filter_map(|line| line.splitn(3, ' ').nth(2));
    for prefix in prefixes {
        if names.clone().any(|name| namespace_token(name, prefix)) {
            return Err(format!("Hello retained a symbol from {prefix}"));
        }
    }
    Ok(())
}

fn hello_symbols(symbols: &str) -> Result<()> {
    verify::no_driver(symbols)?;
    refuse_symbols(symbols, &REFUSED)?;
    refuse_symbols(symbols, &PLAIN_ONLY)?;
    if symbols.contains(CHECKED_ROUTER) {
        return Err("core-only Hello retained the checked router".into());
    }
    Ok(())
}

#[test]
fn refused_namespaces_match_whole_tokens() {
    for name in ["app::my_gimli::decode", "<app_url::Resolver>::visit"] {
        hello_symbols(&format!("0000000000004000 t {name}")).unwrap();
    }
    for namespace in REFUSED.into_iter().chain(PLAIN_ONLY) {
        let symbol = format!("0000000000004000 t <&{namespace}Item as Trait>::run");
        assert_eq!(
            hello_symbols(&symbol).unwrap_err(),
            format!("Hello retained a symbol from {namespace}")
        );
    }
}

/// How far a library may leave its record (LLP 1172.006 E9).
const LIBRARY_ROOM: u64 = 1024;

/// A library differs from its record by less than [`LIBRARY_ROOM`]. It starts at [`PAGE`] and the
/// signing block at the next multiple of 4096 after it, so the sizes of the APK and of the ZIP
/// overhead follow from the library's. Every other part equals its record.
fn check_measured(actual: Sizes, measured: Sizes) -> Result<()> {
    let mut expected = measured;
    if measured.library > 0 && actual.library.abs_diff(measured.library) < LIBRARY_ROOM {
        let end = |library: u64| (PAGE + library).next_multiple_of(4096);
        let padding = |library: u64| end(library) - library;
        expected.library = actual.library;
        expected.apk = measured.apk + end(actual.library) - end(measured.library);
        expected.zip_overhead =
            measured.zip_overhead + padding(actual.library) - padding(measured.library);
    }
    let differences: Vec<_> = actual
        .parts()
        .into_iter()
        .zip(expected.parts())
        .filter(|((_, actual), (_, expected))| actual != expected)
        .map(|((part, actual), (_, expected))| format!("{part}: {actual} B, measured {expected} B"))
        .collect();
    if differences.is_empty() {
        Ok(())
    } else {
        Err(differences.join(", "))
    }
}

#[test]
fn a_library_may_leave_its_record_by_less_than_one_kib() {
    let record = Sizes {
        apk: 807_258,
        library: 784_000,
        dex: 892,
        resources: 1231,
        plan: 257,
        signature: 4096,
        zip_overhead: 16_782,
    };
    let moved = |bytes: i64| Sizes {
        library: record.library.strict_add_signed(bytes),
        zip_overhead: record.zip_overhead.strict_add_signed(-bytes),
        ..record
    };
    for bytes in [-1023, 1023] {
        check_measured(moved(bytes), record).unwrap();
    }
    for bytes in [-1024, 1024] {
        let refusal = check_measured(moved(bytes), record).unwrap_err();
        assert!(refusal.starts_with("library: "), "{refusal}");
    }
    // This library ends where the signing block starts. One more byte moves that block by 4096.
    let full = Sizes {
        library: 786_432,
        zip_overhead: 14_350,
        ..record
    };
    let next = Sizes {
        apk: 811_354,
        library: 786_433,
        zip_overhead: 18_445,
        ..record
    };
    check_measured(next, full).unwrap();
    check_measured(full, next).unwrap();
    // An entry that nobody recorded, and a byte in a part without engine code.
    let entry = Sizes {
        apk: record.apk + 100,
        zip_overhead: record.zip_overhead + 100,
        ..record
    };
    let dex = Sizes {
        dex: record.dex + 1,
        zip_overhead: record.zip_overhead - 1,
        ..record
    };
    for (sizes, part) in [(entry, "apk: "), (dex, "dex: ")] {
        let refusal = check_measured(sizes, record).unwrap_err();
        assert!(refusal.starts_with(part), "{refusal}");
    }
}

fn target_config_fixture(directory: &Path) -> PathBuf {
    use std::{env, os::unix::fs::symlink};

    let cargo_home = env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| env::home_dir().unwrap().join(".cargo"));
    let fixture = directory.join("cargo-home");
    fs::create_dir(&fixture).unwrap();
    for name in ["registry", "git"] {
        let source = cargo_home.join(name);
        if source.exists() {
            symlink(source, fixture.join(name)).unwrap();
        }
    }
    fixture
}

fn cargo_plan_setting(home: &Path, wrong_plan: &Path, force: bool) {
    let path = toml::Value::String(wrong_plan.to_str().unwrap().into());
    let setting = if force {
        format!("{{ value = {path}, force = true, relative = true }}")
    } else {
        path.to_string()
    };
    fs::write(
        home.join("config.toml"),
        format!(
            "[target.aarch64-linux-android]\nrustflags = ['-Cforce-unwind-tables=yes']\n[env]\nEXACT_REMAP_ROOT = {{ value = '', force = true }}\nEXACT_ANDROID_PLAN = {setting}\n",
        ),
    )
    .unwrap();
}

fn cargo_receipt(directory: &Path, command: &std::process::Command) -> std::ffi::OsString {
    use std::{env, os::unix::fs::PermissionsExt};

    let cargo = directory.join("cargo");
    fs::write(
        &cargo,
        r#"#!/bin/sh
if [ "$1" = build ] && [ "$2" = --message-format=json ]; then
    if [ "$EXACT_TEST_DROP_PLAN" = 1 ]; then
        for argument do
            shift
            case "$argument" in
                --config=env.EXACT_ANDROID_PLAN.*) ;;
                *) set -- "$@" "$argument" ;;
            esac
        done
    fi
    "$EXACT_TEST_CARGO" "$@" > "$EXACT_TEST_MESSAGES"
    status=$?
    cat "$EXACT_TEST_MESSAGES"
    exit "$status"
fi
exec "$EXACT_TEST_CARGO" "$@"
"#,
    )
    .unwrap();
    fs::set_permissions(cargo, fs::Permissions::from_mode(0o755)).unwrap();
    let path = command
        .get_envs()
        .find(|(name, _)| *name == "PATH")
        .unwrap();
    env::join_paths(
        std::iter::once(directory.to_path_buf()).chain(env::split_paths(path.1.unwrap())),
    )
    .unwrap()
}

fn hello_receipt(workspace: &Path, messages: &str) -> (PathBuf, bool) {
    let manifest = workspace.join("android/hello/Cargo.toml");
    let library = build::hello_artifact(workspace, "android/hello/Cargo.toml", messages).unwrap();
    let artifact = messages
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
        .find(|message| {
            message["reason"] == "compiler-artifact"
                && message["manifest_path"].as_str().map(Path::new) == Some(&manifest)
                && message["target"]["name"] == "hello_android"
        })
        .unwrap();
    (library, artifact["fresh"].as_bool().unwrap())
}

fn generated_hello_links(messages: &str) -> String {
    let rows: Vec<serde_json::Value> = messages
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let package = &rows
        .iter()
        .find(|row| {
            row["reason"] == "compiler-artifact" && row["target"]["name"] == "hello_android"
        })
        .unwrap()["package_id"];
    let script = rows
        .iter()
        .find(|row| row["reason"] == "build-script-executed" && row["package_id"] == *package)
        .unwrap();
    let output = Path::new(script["out_dir"].as_str().unwrap());
    fs::read_to_string(output.join("links.rs")).unwrap()
}

fn signed_plan(sdk: &sdk::Sdk, apk: &Path) -> Vec<u8> {
    let payload = sdk
        .command(Path::new("/usr/bin/unzip"))
        .arg("-p")
        .arg(apk)
        .arg(PLAN)
        .output()
        .unwrap();
    assert!(
        payload.status.success(),
        "{}",
        String::from_utf8_lossy(&payload.stderr)
    );
    payload.stdout
}

const HELLO: &str = "android/hello/Cargo.toml";

/// Hello built from an app with `delivery.json` links the delivery entry points, stores the
/// bootstrap, and is measured against its own ledger row, which plain Hello's row would refuse.
#[test]
#[ignore = "requires the Android SDK, NDK, and JDK"]
fn hourly_builds_an_opted_in_hello_against_its_delivery_row() {
    use delivery_fixture::{app_with, key, now, signed_root, DAY};
    let workspace = workspace().unwrap();
    let ledger = ledger::Ledger::read(include_str!("../../ledger.toml")).unwrap();
    let output = std::env::var_os("CARGO_TARGET_DIR")
        .map(|target| workspace.join(target))
        .unwrap_or_else(std::env::temp_dir);
    let scratch = tempfile::tempdir_in(output).unwrap();
    let app = app_with(&signed_root(&key(), now() - DAY));
    let source = app.path().join("app.contract");
    fs::copy(workspace.join("apps/hello/app.contract"), &source).unwrap();
    let delivery = delivery::inputs(&workspace, Product::Hello, app.path()).unwrap();
    let bootstrap = delivery.as_ref().unwrap().bootstrap.len() as u64;
    let inputs = build::Inputs {
        app: &source,
        ceiling: ledger.hello_delivery.ceiling,
        delivery,
        modules: Vec::new(),
    };
    let sizes = build::build_with(
        Product::Hello,
        scratch.path(),
        inputs,
        |workspace, sdk, plan| {
            let linked = build::link_hello(workspace, sdk, plan, true)?;
            refuse_symbols(&build::linked_symbols(sdk, &linked.0)?, &REFUSED)?;
            Ok(linked)
        },
    )
    .unwrap();
    println!("opted-in Hello {sizes:?}, bootstrap {bootstrap} B");
    check_measured(sizes, ledger.hello_delivery.measured).unwrap();
    assert!(sizes.check(ledger.row(Product::Hello).ceiling).is_err());
    assert!(
        sizes.plan > bootstrap,
        "the bootstrap is counted with the plan"
    );
}

/// An APK built with a resolved notifications `local` slice carries its delivery receiver,
/// unexported, in the binary manifest `aapt2` linked into the signed APK.
#[test]
#[ignore = "requires the Android SDK and JDK"]
fn hourly_links_module_manifest_fragments_into_the_apk() {
    let workspace = workspace().unwrap();
    let output = std::env::var_os("CARGO_TARGET_DIR")
        .map(|target| workspace.join(target))
        .unwrap_or_else(std::env::temp_dir);
    let scratch = tempfile::tempdir_in(output).unwrap();
    let modules = modules_fixture::notifications_local();
    build(Product::Reference, scratch.path(), &modules).unwrap();
    let sdk = sdk::Sdk::resolve(&workspace, false).unwrap();
    let apk = scratch.path().join(Product::Reference.apk_name());
    let tree = sdk::run(
        sdk.command(&sdk.aapt2)
            .args(["dump", "xmltree", "--file", "AndroidManifest.xml"])
            .arg(&apk),
        "dump the APK manifest",
    )
    .unwrap();
    let elements: Vec<&str> = tree.split("E: ").collect();
    let receiver = elements
        .iter()
        .find(|element| {
            element.starts_with("receiver") && element.contains(modules_fixture::RECEIVER)
        })
        .unwrap_or_else(|| panic!("no delivery receiver in the APK manifest:\n{tree}"));
    assert!(
        receiver.contains("android:exported(0x01010010)=false"),
        "{receiver}"
    );
    assert!(
        tree.contains("android.permission.POST_NOTIFICATIONS"),
        "{tree}"
    );
}

#[test]
#[ignore = "requires the Android SDK, NDK, and JDK"]
fn hourly_builds_and_verifies_both_apks() {
    let workspace = workspace().unwrap();
    let start = Instant::now();
    let sdk = sdk::Sdk::resolve(&workspace, true).unwrap();
    let elapsed = start.elapsed();
    println!("Android preflight: {:.3} s", elapsed.as_secs_f64());
    assert!(elapsed.as_secs_f64() < 1.0, "preflight took {elapsed:?}");
    for tool in [&sdk.d8, &sdk.apksigner] {
        let command = sdk.command(tool);
        let (_, path) = command
            .get_envs()
            .find(|(name, _)| *name == "PATH")
            .unwrap();
        assert_eq!(
            std::env::split_paths(path.unwrap()).next().as_deref(),
            sdk.javac.parent()
        );
    }

    let ledger = ledger::Ledger::read(include_str!("../../ledger.toml")).unwrap();
    let output = std::env::var_os("CARGO_TARGET_DIR")
        .map(|target| workspace.join(target))
        .unwrap_or_else(std::env::temp_dir);
    let scratch = tempfile::tempdir_in(output).unwrap();
    let wrong_plan = scratch.path().join("lists.plan");
    sdk::run(
        build::cargo(&workspace, &sdk)
            .args([
                "run",
                "--locked",
                "-p",
                "contract",
                "--bin",
                "contract",
                "--",
                "build",
                "apps/apple-list/app.contract",
                "--target",
                "ios",
                "-o",
            ])
            .arg(&wrong_plan),
        "compile the plan that asks for unselected links",
    )
    .unwrap();
    let cargo_fixture = tempfile::tempdir().unwrap();
    let cargo_home = target_config_fixture(cargo_fixture.path());
    cargo_plan_setting(&cargo_home, &wrong_plan, true);
    let cargo = build::cargo(&workspace, &sdk);
    let path = cargo_receipt(cargo_fixture.path(), &cargo);
    let messages = cargo_fixture.path().join("cargo-messages.jsonl");
    let core = scratch.path().join("signed-hello.plan");
    build::compile_plan(
        &workspace,
        &sdk,
        Path::new("apps/hello/app.contract"),
        &core,
    )
    .unwrap();
    let core = fs::read(&core).unwrap();
    for product in [Product::Reference, Product::Hello] {
        let start = Instant::now();
        let name = match product {
            Product::Hello => "hello",
            Product::Reference => "reference",
        };
        let build = |drop_plan: bool| {
            let mut cli = sdk.command(Path::new(env!("CARGO_BIN_EXE_exact-android-tool")));
            cli.env("PATH", &path)
                .env("CARGO_HOME", &cargo_home)
                .env("EXACT_TEST_CARGO", cargo.get_program())
                .env("EXACT_TEST_MESSAGES", &messages)
                .env("EXACT_TEST_DROP_PLAN", if drop_plan { "1" } else { "0" })
                .env("RUSTC_WORKSPACE_WRAPPER", "/usr/bin/env")
                .args(["build", name])
                .arg(scratch.path());
            sdk::run(&mut cli, "build and sign an APK through the CLI")
        };
        let output = build(false).unwrap();
        let artifact = scratch.path().join(product.apk_name());
        if matches!(product, Product::Hello) {
            assert!(
                signed_plan(&sdk, &artifact) == core,
                "the forced-table Cargo setting changed the signed plan"
            );
        }
        let row = ledger.row(product);
        let sizes = verify::verify_apk(&sdk, &artifact, product, row.ceiling, false).unwrap();
        assert!(
            output.trim_end().ends_with(&format!("{sizes:?}")),
            "{output}"
        );
        check_measured(sizes, row.measured).unwrap();
        if matches!(product, Product::Hello) {
            fs::remove_file(&messages).unwrap();
            cargo_plan_setting(&cargo_home, &wrong_plan, false);
            let repeated = build(false).unwrap();
            assert!(
                signed_plan(&sdk, &artifact) == core,
                "the scalar Cargo setting changed the signed plan"
            );
            assert!(
                repeated.trim_end().ends_with(&format!("{sizes:?}")),
                "{repeated}"
            );
            let (_, fresh) = hello_receipt(&workspace, &fs::read_to_string(&messages).unwrap());
            assert!(
                fresh,
                "unchanged Hello CLI build must reuse the linked cdylib"
            );
            println!("unchanged Hello CLI cdylib: fresh={fresh}");
            assert!(
                generated_hello_links(&fs::read_to_string(&messages).unwrap())
                    .contains("routes: None"),
                "core-only Hello must omit routes"
            );
            let signed = fs::read(&artifact).unwrap();
            cargo_plan_setting(&cargo_home, &wrong_plan, true);
            let refusal = build(true).unwrap_err();
            assert!(
                refusal.contains("missing links: requests, lists"),
                "{refusal}"
            );
            assert_eq!(fs::read(&artifact).unwrap(), signed);
            println!("forced Cargo plan seed refused: missing links: requests, lists");
        }
        assert_eq!(sizes.apk, artifact.metadata().unwrap().len());
        assert_eq!(
            sizes.apk,
            sizes.library
                + sizes.dex
                + sizes.resources
                + sizes.plan
                + sizes.signature
                + sizes.zip_overhead
        );
        assert_eq!(sizes.library > 0, matches!(product, Product::Hello));
        assert_eq!(sizes.plan > 0, matches!(product, Product::Hello));
        assert!(sizes.dex > 0 && sizes.resources > 0 && sizes.signature > 0);
        println!(
            "{product:?} {sizes:?} ({:.3} s)",
            start.elapsed().as_secs_f64()
        );
        if matches!(product, Product::Reference) {
            let ceiling = row.ceiling;
            let mut bytes = fs::read(&artifact).unwrap();
            let dex: Vec<_> = bytes
                .windows(4)
                .enumerate()
                .filter_map(|(index, magic)| (magic == b"dex\n").then_some(index))
                .collect();
            let [offset] = dex.as_slice() else {
                panic!("expected one stored DEX payload")
            };
            bytes[offset + 8] ^= 1;
            let damaged = scratch.path().join("damaged.apk");
            fs::write(&damaged, bytes).unwrap();
            let error = verify::verify_apk(&sdk, &damaged, product, ceiling, false).unwrap_err();
            assert!(error.starts_with("verify APK signature failed"), "{error}");
            println!("signed payload seed refused: {error}");
        }
    }

    let hello = scratch.path().join(Product::Hello.apk_name());
    let verified = fs::read(&hello).unwrap();
    let shipped = || build::Inputs {
        app: Path::new("apps/hello/app.contract"),
        ceiling: ledger.row(Product::Hello).ceiling,
        delivery: None,
        modules: Vec::new(),
    };
    let error =
        build::build_with(Product::Hello, scratch.path(), shipped(), old_hello_recipe).unwrap_err();
    assert!(error.contains("apk exceeds its ledger ceiling"), "{error}");
    assert!(
        error.contains("library exceeds its ledger ceiling"),
        "{error}"
    );
    assert_eq!(fs::read(&hello).unwrap(), verified);
    println!("old recipe refused: {error}");

    let refusal = build::build_with(
        Product::Hello,
        scratch.path(),
        shipped(),
        |workspace, sdk, _| build::link_hello(workspace, sdk, &wrong_plan, false),
    )
    .unwrap_err();
    assert!(
        refusal.contains("Hello's product links do not admit its plan"),
        "{refusal}"
    );
    assert!(
        refusal.contains("missing links: requests, lists"),
        "{refusal}"
    );
    assert_eq!(fs::read(&hello).unwrap(), verified);
    println!("unselected plan seed refused: missing links: requests, lists");

    let source = scratch.path().join("routed.contract");
    fs::write(
        &source,
        "routes nav\n  home \"/\"\n  detail \"/detail\"\ncomponent App\n  view\n    text \"Routed\"\n",
    )
    .unwrap();
    let routed = scratch.path().join("routed.plan");
    build::compile_plan(&workspace, &sdk, &source, &routed).unwrap();

    // The library is linked from the plan the APK stages and signs, or nothing is signed.
    let refusal = build::build_with(
        Product::Hello,
        scratch.path(),
        shipped(),
        |workspace, sdk, _| build::link_hello(workspace, sdk, &routed, false),
    )
    .unwrap_err();
    assert!(
        refusal.starts_with("Hello's library admitted plan ")
            && refusal.ends_with("; link the staged plan"),
        "{refusal}"
    );
    assert_eq!(fs::read(&hello).unwrap(), verified);
    // Seed: a check against the plan handed to the link accepts the routed library.
    let (_, messages) = build::link_hello(&workspace, &sdk, &routed, false).unwrap();
    let routed_digest = {
        use sha2::{Digest, Sha256};
        format!("{:x}", Sha256::digest(fs::read(&routed).unwrap()))
    };
    assert_eq!(build::admitted_plan(&messages).unwrap(), routed_digest);
    println!("mismatched plan refused: {refusal}");
    let core = scratch.path().join("warm-hello.plan");
    assert!(!core.to_str().unwrap().contains(['\r', '\n']));
    build::compile_plan(
        &workspace,
        &sdk,
        Path::new("apps/hello/app.contract"),
        &core,
    )
    .unwrap();
    let newline = scratch.path().join("unwatchable\nhello.plan");
    fs::copy(&core, &newline).unwrap();
    let cache = build::link_cache(build::cargo(&workspace, &sdk)).unwrap();
    let export = |plan, fixed_text| {
        let mut command = build::hello_link_command(
            || build::cargo(&workspace, &sdk),
            &workspace,
            &cache,
            &sdk.clang,
            plan,
            if fixed_text { &build::FIXED_TEXT } else { &[] },
        )
        .unwrap();
        // These fixtures bypass staging to exercise Cargo's handling of the plan path.
        command.env("EXACT_ORIGIN_CODE", "paged");
        let (library, messages) =
            build::export_hello(&workspace, Path::new(HELLO), plan, command).unwrap();
        let (_, fresh) = hello_receipt(&workspace, &messages);
        (library, fresh)
    };
    let (routed_library, core_library) = std::thread::scope(|scope| {
        let routed_link = scope.spawn(|| export(&routed, false).0);
        let core_link = scope.spawn(|| export(&newline, true).0);
        (routed_link.join().unwrap(), core_link.join().unwrap())
    });
    let symbols = build::linked_symbols(&sdk, &routed_library).unwrap();
    assert!(
        symbols.contains(CHECKED_ROUTER),
        "the routed plan must link the checked router"
    );
    hello_symbols(&build::linked_symbols(&sdk, &core_library).unwrap()).unwrap();
    let library = fs::read(&core_library).unwrap();
    assert!(
        !library
            .windows(b"table.field_defaults".len())
            .any(|s| s == b"table.field_defaults"),
        "Hello linked the field default reader"
    );

    let (library, fresh) = export(&core, false);
    assert!(!fresh, "switching to the watched plan path must rebuild");
    assert!(!build::linked_symbols(&sdk, &library)
        .unwrap()
        .contains(FORMATTING));
    let (_, fresh) = export(&core, false);
    assert!(
        fresh,
        "the unchanged plan at the watched path must be fresh"
    );
    fs::write(
        &source,
        "component App\n  view\n    text formatNumber(3, \"decimal\")\n",
    )
    .unwrap();
    let format = scratch.path().join("format.plan");
    build::compile_plan(&workspace, &sdk, &source, &format).unwrap();
    fs::copy(format, &core).unwrap();
    let (library, fresh) = export(&core, false);
    assert!(!fresh, "rewriting the watched plan in place must rebuild");
    assert!(
        build::linked_symbols(&sdk, &library)
            .unwrap()
            .contains(FORMATTING),
        "a warm link must select the formatter after the plan changes at the same path"
    );
    println!("watched plan cdylib: unchanged fresh=true, rewritten fresh={fresh}");

    fs::copy(&core, &newline).unwrap();
    let (library, _) = export(&newline, false);
    assert!(build::linked_symbols(&sdk, &library)
        .unwrap()
        .contains(FORMATTING));
    let (_, fresh) = export(&newline, false);
    assert!(
        !fresh,
        "the newline path must keep Cargo rerunning the build script"
    );
    println!("newline-path fallback cdylib: unchanged fresh={fresh}");
    assert!(
        fs::read(hello).unwrap() == verified,
        "the other links changed the signed Hello APK"
    );
}

/// The release's library runs only on Android. Its session, links and settings also run here.
#[test]
#[ignore = "builds Hello's session for this computer"]
fn hourly_refuses_another_plan_in_hellos_session() {
    let workspace = workspace().unwrap();
    let plans = tempfile::tempdir().unwrap();
    let stage = |name: &str, plan: &exact_plan::Plan| {
        assert_eq!(
            plan::is_fixed_text(plan),
            matches!(name, "hello" | "replacement"),
            "{name}"
        );
        let path = plans.path().join(name).with_extension("plan");
        fs::write(&path, plan.encode()).unwrap();
        path
    };
    let app = |body: &str| contract::compile(&format!("component App:\n{body}")).unwrap();
    for (name, body) in [
        ("replacement", "  view:\n    text \"Replacement\"\n"),
        ("state", "  state n = 1\n  view:\n    text `${n}`\n"),
        ("container", "  view:\n    column:\n      text \"x\"\n"),
        ("styled", "  view:\n    text \"x\" font-size=20\n"),
    ] {
        stage(name, &app(body));
    }
    let hello = contract::compile_path(&workspace.join("apps/hello/app.contract")).unwrap();
    let hello = stage("hello", &hello);
    // Settings for a named target stay out of the build scripts.
    let command = ["test", "--locked", "--target", "host-tuple"];
    let build = |plan: &Path, code: Option<&str>| {
        let mut cargo = std::process::Command::new(env!("CARGO"));
        cargo
            .current_dir(&workspace)
            .env("EXACT_ANDROID_PLAN", plan)
            .env("CARGO_ENCODED_RUSTFLAGS", build::FIXED_TEXT.join("\u{1f}"))
            .env_remove("EXACT_ORIGIN_CODE")
            .envs(code.map(|code| ("EXACT_ORIGIN_CODE", code)))
            .args(command)
            .args(["-p", "exact-android-hello", "--test", "fixed_text"])
            .args(["--", "--nocapture"]);
        cargo.output().unwrap()
    };
    // With other parts the engine would link, and refuse the plan at launch.
    let defaults = "  state row = Row()\n  view:\n    text (row.pin ? \"yes\" : \"no\")\n\ntype Row = { pin: bool = false }\n";
    let shared = "  state n = 2\n  view:\n    column:\n      let ids = range(n)\n      text `${ids.length}`\n      text `${ids.length}!`\n";
    for (name, given, fix, body) in [
        (
            "defaults",
            None,
            "Set EXACT_ORIGIN_CODE to `paged+defaults`",
            defaults,
        ),
        (
            "undecodable",
            Some("paged"),
            "Unset EXACT_ORIGIN_CODE",
            defaults,
        ),
        (
            "shared",
            Some("paged"),
            "Set EXACT_ORIGIN_CODE to `paged+shared`",
            shared,
        ),
    ] {
        let refused = build(&stage(name, &app(body)), given);
        let error = String::from_utf8_lossy(&refused.stderr);
        assert!(!refused.status.success() && error.contains(fix), "{error}");
    }
    // The crates of an Android build must compile before the script can refuse the plan.
    let refused = std::process::Command::new(env!("CARGO"))
        .current_dir(&workspace)
        .env("EXACT_ANDROID_PLAN", stage("cross", &app(defaults)))
        .env_remove("EXACT_ORIGIN_CODE")
        .args(["check", "--locked", "--target", sdk::RUST_TARGET])
        .args(["-p", "exact-android-hello"])
        .output()
        .unwrap();
    let error = String::from_utf8_lossy(&refused.stderr);
    assert!(
        !refused.status.success() && error.contains("Set EXACT_ORIGIN_CODE to `paged+defaults`"),
        "{error}"
    );
    let output = build(&hello, Some("paged"));
    let shown = String::from_utf8_lossy(&output.stdout);
    println!("{shown}{}", String::from_utf8_lossy(&output.stderr));
    // Without its settings the file holds no test.
    assert!(output.status.success() && shown.contains("test result: ok. 1 passed"));
}

/// Links the old Hello example, which reads no plan. It reports the staged plan, as Hello's
/// build script would, so that the ledger is what refuses it.
fn old_hello_recipe(workspace: &Path, sdk: &sdk::Sdk, staged: &Path) -> Result<(PathBuf, String)> {
    let messages = sdk::run(
        build::cargo(workspace, sdk)
            .env("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER", &sdk.clang)
            .env("CC_aarch64_linux_android", &sdk.clang)
            .env("AR_aarch64_linux_android", &sdk.ar)
            .args([
                "rustc",
                "--locked",
                "--release",
                "--message-format=json",
                "--target",
                sdk::RUST_TARGET,
                "-p",
                "exact-android-session",
                "--example",
                "hello_android",
                "--",
                "-C",
                "strip=none",
                "-C",
            ])
            .arg(format!(
                "link-arg=-Wl,--gc-sections,-z,max-page-size={PAGE}"
            )),
        "link the old Hello release fixture",
    )?;
    let library = build::hello_artifact(workspace, "android/session/Cargo.toml", &messages)?;
    let error = hello_symbols(&build::linked_symbols(sdk, &library)?).unwrap_err();
    assert_eq!(error, "Hello retained a symbol from gimli::");
    println!("unselected symbol seed refused: {error}");
    use sha2::{Digest, Sha256};
    let digest = format!("{:x}", Sha256::digest(fs::read(staged).unwrap()));
    let record = serde_json::json!({
        "reason": "build-script-executed",
        "env": [["EXACT_ANDROID_PLAN_SHA256", digest]],
    });
    Ok((library, format!("{messages}\n{record}")))
}

#[test]
fn names_unsupported_build_options_before_creating_output() {
    use std::process::Command;

    let scratch = tempfile::tempdir().unwrap();
    let directory = scratch.path().join("apk");
    for option in [
        "Gradle",
        "AAB",
        "bundletool",
        "R8",
        "ProGuard",
        "Kotlin",
        "--abi",
        "toolchain-pack",
        "--signing-key",
        "install",
        "launch",
    ] {
        let result = Command::new(env!("CARGO_BIN_EXE_exact-android-tool"))
            .args(["build", "hello"])
            .arg(&directory)
            .arg(option)
            .output()
            .unwrap();
        assert!(!result.status.success());
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(error.contains(option), "expected {option:?} in {error:?}");
        assert!(!directory.exists());
    }
    let result = Command::new(env!("CARGO_BIN_EXE_exact-android-tool"))
        .current_dir(scratch.path())
        .env("ANDROID_HOME", scratch.path().join("missing-sdk"))
        .args(["build", "hello", "--signing-key"])
        .output()
        .unwrap();
    assert!(!result.status.success());
    let error = String::from_utf8(result.stderr).unwrap();
    assert!(
        error.contains("--signing-key") && error.contains("option"),
        "{error}"
    );
    assert!(!scratch.path().join("--signing-key").exists());
}

#[test]
fn refuses_checkout_output_before_sdk_lookup_or_creation() {
    use std::{os::unix::fs::symlink, path::Path, process::Command};

    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scratch = tempfile::tempdir().unwrap();
    let link = scratch.path().join("checkout-link");
    symlink(workspace.join("android/session"), &link).unwrap();
    for directory in [workspace.join("android/session"), link.join("new-output")] {
        let result = Command::new(env!("CARGO_BIN_EXE_exact-android-tool"))
            .env("ANDROID_HOME", scratch.path().join("missing-sdk"))
            .args(["build", "reference"])
            .arg(directory)
            .output()
            .unwrap();
        assert!(!result.status.success());
        let error = String::from_utf8(result.stderr).unwrap();
        assert!(
            error.contains("checkout") && error.contains("target/"),
            "{error}"
        );
    }
    assert!(!link.join("new-output").exists());
}

/// A module can declare a stream that the app does not read, and Android generates both calls.
#[test]
fn a_latest_value_stream_is_shared_only_if_the_app_reads_it() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path().join("app");
    fs::create_dir_all(app.join("modules/meter/android")).unwrap();
    let declaration = "module:\n  read count() -> number\n  stream level: number latest-value\n  stream steps: number lossless(2)\n";
    for (path, text) in [
        (
            "app.json",
            r#"{"app":{"id":"example.meter","name":"Meter"},"packages":["local/meter"]}"#,
        ),
        ("modules/meter/module.contract", declaration),
        ("modules/meter/android/Meter.kt", ""),
    ] {
        fs::write(app.join(path), text).unwrap();
    }
    for (call, task) in [
        ("count", true),
        ("steps", false),
        ("steps", true),
        ("level", true),
    ] {
        let shares = call == "level";
        let change = if task {
            "  state total = 0\n  task collect when current(value) key=value:\n    change(add)\n  action add:\n    total = total + value\n"
        } else {
            ""
        };
        let source = format!("use {call} from \"local/meter\"\ncomponent App:\n  resource value = {call}() as shape number\n{change}  view:\n    text `${{value}}`\n");
        fs::write(app.join("app.contract"), source).unwrap();
        let plan = contract::compile_path(&app.join("app.contract")).unwrap();
        let file = tmp.path().join("app.plan");
        fs::write(&file, plan.encode()).unwrap();
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_exact-android-tool"))
            .arg("stage-native-views")
            .args([&file, &app, &tmp.path().join(format!("{call}-{task}"))])
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&result.stderr);
        assert!(result.status.success(), "{error}");
        let changes = format!("lossless_changes={}", u8::from(task && call == "steps"));
        let flag = format!("shared_streams={}", u8::from(shares));
        let flags = String::from_utf8(result.stdout).unwrap();
        assert!(!flags.contains("module_streams=1"), "{call}: {flags}");
        assert!(flags.lines().any(|line| line == changes), "{call}: {flags}");
        assert!(flags.lines().any(|line| line == flag), "{call}: {flags}");
    }
}

#[test]
fn only_the_script_stream_adapter_selects_readers() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("app.ibc");
    for (operation, expected) in [("local/meter#count", 0), ("@stream local/meter#steps", 1)] {
        let source = format!(
            r#"export function read() {{ return __exact_turn_host("{operation}", "{{}}") }}"#
        );
        let ibc = exact_js_ibex_compile::compile_module("app.ts", &source).unwrap();
        fs::write(&file, ibc.bytes).unwrap();
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_exact-android-tool"))
            .arg("ibex-features")
            .arg(&file)
            .output()
            .unwrap();
        assert!(result.status.success(), "{result:?}");
        let flags = String::from_utf8(result.stdout).unwrap();
        assert!(
            flags
                .lines()
                .any(|line| line == format!("module_streams={expected}")),
            "{flags}"
        );
    }
}

#[test]
fn viewport_scheme_selection_matches_the_plan_and_the_packaged_bridge() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let manifest = r#"{"app":{"id":"test.scheme","name":"Scheme"}}"#;
    fs::write(app.join("app.json"), manifest).unwrap();
    for (field, ty, reads) in [
        ("safeAreaTop", "number", false),
        ("prefersColorScheme", "string", true),
    ] {
        let plan = contract::compile(&format!(
            "type Media = {{ {field}: {ty} }}\ncomponent App:\n  resource vp = exactViewport() as shape Media\n  view:\n    text `${{vp.{field}}}`\n"
        )).unwrap();
        fs::write(app.join("app.plan"), plan.encode()).unwrap();
        let result = std::process::Command::new(env!("CARGO_BIN_EXE_exact-android-tool"))
            .current_dir(app)
            .args(["stage-native-views", "app.plan", ".", "providers"])
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stderr)
        );
        let flag = format!("viewport_scheme={}", u8::from(reads));
        assert!(String::from_utf8(result.stdout)
            .unwrap()
            .lines()
            .any(|s| s == flag));
        let host = windows_host::Features::for_plan(&plan);
        let kotlin =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../hybrid/app/src/main/java/exact/android");
        let sources = host.kotlin_sources(&kotlin, app).unwrap();
        assert_eq!(
            sources.contains(&kotlin.join("scheme/WindowScheme.kt")),
            reads
        );
        assert_eq!(
            sources.contains(&kotlin.join("WindowSchemeStub.kt")),
            !reads
        );
        assert_eq!(host.jni_map().contains("WindowScheme_setDark"), reads);
        for mask in 0..8 {
            let reload = mask & 4 != 0;
            let mut exports = String::new();
            if reload {
                exports.push_str("EXACT_RELOADABLE R\n");
            }
            if mask & 2 != 0 {
                exports.push_str("Java_exact_android_WindowScheme_setDark T\n");
            }
            let dex = (mask & 1 != 0)
                .then(|| "exact.android.WindowScheme".to_string())
                .into_iter()
                .collect();
            let expected = if reads || reload { 3 } else { 0 };
            assert_eq!(
                plan::check_scene_wire(&plan, &dex, &exports).is_ok(),
                mask & 3 == expected,
                "{field} {mask}"
            );
        }
        let stub = ["exact.android.WindowSchemeStubKt".to_owned()].into();
        assert!(plan::check_scene_wire(&plan, &stub, "").is_err());
    }
}

#[test]
#[ignore = "requires the Android SDK, NDK, Kotlin and JDK"]
fn hourly_hybrid_offline_permissions() {
    let root = workspace().unwrap();
    let sdk = sdk::Sdk::resolve(&root, false).unwrap();
    let scratch = tempfile::tempdir().unwrap();
    let app = scratch.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::copy(root.join("apps/hello/app.json"), app.join("app.json")).unwrap();
    let apk = scratch.path().join("app.apk");
    let build = |offline: bool| {
        let mut cmd = std::process::Command::new(root.join("android/hybrid/build.sh"));
        cmd.arg(&app)
            .args(["--profile", "release", "--out"])
            .arg(&apk);
        if offline {
            cmd.arg("--offline");
        }
        sdk::run(&mut cmd, "build hybrid APK")
    };
    let check = |network: bool| {
        let permissions = sdk::run(
            sdk.command(&sdk.aapt2)
                .args(["dump", "permissions"])
                .arg(&apk),
            "read packaged permissions",
        )
        .unwrap();
        for name in ["INTERNET", "ACCESS_NETWORK_STATE"] {
            assert_eq!(
                permissions.contains(&format!("android.permission.{name}")),
                network,
                "{permissions}"
            );
        }
    };
    let source = app.join("app.contract");
    fs::copy(root.join("apps/hello/app.contract"), &source).unwrap();
    build(true).unwrap();
    check(false);
    fs::write(source, "component App:\n  view:\n    image \"https://cdn.invalid/card.png\" width=96 height=48 alt=\"\"\n").unwrap();
    let error = build(true).unwrap_err();
    assert!(
        error.contains("--offline") && error.contains("image"),
        "{error}"
    );
    build(false).unwrap();
    check(true);
}

#[test]
fn offline_build_refuses_conflicting_inputs_before_compiling() {
    let root = workspace().unwrap();
    let app = tempfile::tempdir().unwrap();
    let check = |args: &[&str], reason: &str| {
        let out = std::process::Command::new(root.join("android/hybrid/build.sh"))
            .arg(app.path())
            .arg("--offline")
            .args(args)
            .env("EXACT_ANDROID_TOOLS", "/usr/bin/false")
            .output()
            .unwrap();
        let message = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{message}");
        assert!(
            message.contains("--offline") && message.contains(reason),
            "{message}"
        );
    };
    for flag in ["--allow-cleartext", "--all-features"] {
        check(&[flag], flag);
    }
    check(&["--play-input", "play"], "--play-input");
    fs::write(
        app.path().join("delivery.json"),
        r#"{"target":"android-arm64"}"#,
    )
    .unwrap();
    check(&[], "delivery.json");
}

#[test]
fn offline_build_checks_event_streams_and_signed_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let root = workspace().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let tool = dir.path().join("aapt2");
    fs::write(
        &tool,
        r#"#!/bin/sh
[ "$*" = "dump permissions ./signed.apk" ] || exit 3
echo "uses-permission: name='$permission'"
"#,
    )
    .unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
    let probe = |script: &str, permission: &str, reason: Option<&str>| {
        let out = std::process::Command::new("sh")
            .current_dir(dir.path())
            .env("root", &root)
            .env("permission", permission)
            .args(["-ec", script])
            .output()
            .unwrap();
        let message = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.success(), reason.is_none(), "{message}");
        if let Some(reason) = reason {
            assert!(
                message.contains(reason) && message.contains("--offline"),
                "{message}"
            );
        }
    };
    let setup = r#"offline=1 stage=. app_dir=. build_tools=. allow_cleartext=0 all_features=0 play_input=
. "$root/android/hybrid/offline.sh""#;
    probe(
        &format!("{setup}\nhost_tool() {{ echo stream; }}\nstage_event_streams"),
        "",
        Some("event_streams"),
    );
    // Run the verification step after signing, through the handoff to the host verifier.
    let package = include_str!("../../hybrid/package-apk.sh");
    let verify = package
        .split_once("[6/6]")
        .unwrap()
        .1
        .split_once('\n')
        .unwrap()
        .1
        .split_once("host_tool exact-android-tool")
        .unwrap()
        .0;
    let check = format!("{setup}\n{verify}");
    for name in [
        "android.permission.INTERNET",
        "android.permission.ACCESS_NETWORK_STATE",
    ] {
        probe(&check, name, Some("signed APK"));
    }
    probe(
        &check,
        "com.example.android.permission.INTERNET_EXTRA",
        None,
    );
}

#[test]
fn standalone_actor_binds_the_manifest_sources_to_one_apk() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    fs::write(app.join("app.json"), r#"{"app":{"id":"test.actor","name":"Reader"},"dataActor":{"scope":"session-reset","sources":["notes","count"]}}"#).unwrap();
    let plan = contract::compile("component App:\n  view:\n    text \"Reader\"\n").unwrap();
    fs::write(app.join("app.plan"), plan.encode()).unwrap();
    let staged = std::process::Command::new(env!("CARGO_BIN_EXE_exact-android-tool"))
        .current_dir(app)
        .args(["stage-native-views", "app.plan", ".", "providers"])
        .output()
        .unwrap();
    assert!(staged.status.success(), "{staged:?}");
    fs::write(app.join("providers.meta"), staged.stdout).unwrap();

    let build = include_str!("../../hybrid/build.sh");
    let calls = &build[build.find("if [ \"$has_local_calls\" = 1 ] ||").unwrap()
        ..build.find("host_app_code=0").unwrap()];
    let options = &build[..build.find("jni_map_file=").unwrap()];
    let options = &options[options.rfind("for option in").unwrap()..];
    let probe = format!(
        r#"set -e
stage=. drawn= all_features=1 has_local_calls=0 has_ibc=1 has_app_http=0
. "$1"
{calls}
{options}
sh -c 'echo "$EXACT_ANDROID_ACTOR"'
echo "$all_features $rustflags $cargo_feature_flags"
"#
    );
    for installed in ["0", "1"] {
        let out = std::process::Command::new("/bin/sh")
            .current_dir(app)
            .env("installed", installed)
            .env_remove("EXACT_ANDROID_ACTOR")
            .args([
                "-c",
                &probe,
                "probe",
                concat!(env!("CARGO_MANIFEST_DIR"), "/../hybrid/provider-flags.sh"),
            ])
            .output()
            .unwrap();
        if installed == "1" {
            assert!(
                !out.status.success()
                    && String::from_utf8_lossy(&out.stderr).contains("source checkout"),
                "{out:?}"
            );
        } else {
            assert!(out.status.success(), "{out:?}");
            let flags = String::from_utf8(out.stdout).unwrap();
            assert!(flags.starts_with("notes,count\n0 "), "{flags}");
            assert!(
                flags.contains("--cfg exact_local_calls")
                    && flags.contains("--features data-actor"),
                "{flags}"
            );
        }
    }
}

#[test]
fn standalone_actor_module_calls_need_a_calling_source_and_the_provider() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    fs::write(app.join("app.json"), r#"{"app":{"id":"test.actor","name":"Reader"},"dataActor":{"scope":"session-reset","sources":["notes"]}}"#).unwrap();
    let plan = contract::compile(
        "component App:\n  resource label = notes() as shape string else empty()\n  view:\n    text label\n",
    )
    .unwrap();
    fs::write(app.join("app.plan"), plan.encode()).unwrap();
    let build = include_str!("../../hybrid/build.sh");
    let calls = &build[build.find("if [ \"$has_local_calls\" = 1 ] ||").unwrap()
        ..build.find("host_app_code=0").unwrap()];
    let probe = format!(
        r#"set -eu
stage=. drawn= installed=0 rustflags=
. "$1"
{calls}
echo "$rustflags"
"#
    );
    // The bundle exports the reply pump if any source calls. A build with a source map does not
    // say whether the actor does.
    for (actor_modules, pump, calls) in [
        (Some(false), true, false),
        (Some(true), true, true),
        (None, true, true),
        (None, false, false),
    ] {
        let mut exports = vec!["notes", "ask"];
        exports.extend(pump.then_some("__exactLocalPump"));
        let mut bundle = serde_json::json!({ "exports": exports });
        if let Some(calls) = actor_modules {
            bundle["actor_modules"] = calls.into();
        }
        fs::write(app.join("app.bundle.json"), bundle.to_string()).unwrap();
        let staged = std::process::Command::new(env!("CARGO_BIN_EXE_exact-android-tool"))
            .current_dir(app)
            .args(["stage-native-views", "app.plan", ".", "providers"])
            .output()
            .unwrap();
        assert!(staged.status.success(), "{staged:?}");
        fs::write(app.join("providers.meta"), staged.stdout).unwrap();
        for kotlin in [false, true] {
            let out = std::process::Command::new("/bin/sh")
                .current_dir(app)
                .env("has_local_calls", if kotlin { "1" } else { "0" })
                .args([
                    "-c",
                    &probe,
                    "probe",
                    concat!(env!("CARGO_MANIFEST_DIR"), "/../hybrid/provider-flags.sh"),
                ])
                .output()
                .unwrap();
            assert!(out.status.success(), "{out:?}");
            let flags = String::from_utf8(out.stdout).unwrap();
            assert_eq!(flags.contains("exact_no_module_calls"), !kotlin, "{flags}");
            assert_eq!(
                flags.contains("exact_no_actor_modules"),
                !(calls && kotlin),
                "{flags}"
            );
        }
    }
}
