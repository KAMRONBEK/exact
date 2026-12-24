use super::*;
use serde_json::{json, Value};
use std::os::unix::fs::{symlink, PermissionsExt};

fn declare(app: &Path, rows: Value) -> Result<Resources, String> {
    let manifest = json!({"app":{"id":"org.example.client","name":"Client"}, "host": {"macos": {"resources": rows}}});
    fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    plan(app, true)
}

fn mapping(to: &str) -> Value {
    json!({"from": "runtime", "to": to})
}

#[test]
fn only_declared_resources_ship_with_their_layout_and_execute_bits() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let contents = app.join("Contents");
    let unused = plan(app, true).unwrap();
    assert!(unused.is_empty());
    assert_eq!(unused.helper(), None);
    unused.stage(&contents).unwrap();
    assert!(!contents.exists());

    fs::create_dir_all(app.join("runtime/nested/empty")).unwrap();
    let tool = app.join("runtime/nested/tool");
    fs::write(&tool, b"run").unwrap();
    fs::set_permissions(&tool, fs::Permissions::from_mode(0o751)).unwrap();
    fs::write(app.join("readme"), b"help").unwrap();
    fs::create_dir_all(contents.join("Resources")).unwrap();
    let rows =
        json!([mapping("Resources/data/example"), {"from":"readme", "to":"Resources/data/help"}]);
    let resources = declare(app, rows).unwrap();
    assert!(!resources.is_empty());
    resources.stage(&contents).unwrap();
    let data = contents.join("Resources/data");
    assert!(data.join("example/nested/empty").is_dir());
    let copy = data.join("example/nested/tool");
    assert_eq!(fs::read(&copy).unwrap(), b"run");
    assert_eq!(
        fs::metadata(&copy).unwrap().permissions().mode() & 0o111,
        0o111
    );
    assert_eq!(fs::read(data.join("help")).unwrap(), b"help");
    assert!(resources.stage(&contents).is_err());
}

#[test]
fn refuses_ambiguous_paths_generated_names_and_overlapping_destinations() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    fs::write(app.join("runtime"), b"data").unwrap();
    for rows in [
        json!(null),
        json!({}),
        json!([{"from":"runtime"}]),
        json!([{"from":"runtime", "to":"Resources/a", "extra":true}]),
        json!([{"from":"../runtime", "to":"Resources/a"}]),
        json!([{"from":app.join("runtime"), "to":"Resources/a"}]),
        json!([{"from":"./runtime", "to":"Resources/a"}]),
    ] {
        assert!(declare(app, rows.clone()).is_err(), "{rows}");
    }
    for to in [
        "",
        "Resources",
        "MacOS/main",
        "/Resources/a",
        "Resources/a//b",
        "Resources/../Info.plist",
        "Resources/./a",
        "Resources/a\\b",
        "Resources/a:b",
        "Resources/plan.BIN",
        "Resources/ORIGIN.plan/x",
        "Resources/assets/x",
        "Resources/WebViews/a",
        "Resources/delivery-assets.json",
        "Resources/app.ibc",
        "Resources/en.lproj/plan.bin",
        "Resources/trailing.",
        "Resources/ leading",
        "Resources/inner/..",
        "Resources/foo\u{0}",
    ] {
        assert!(declare(app, json!([mapping(to)])).is_err(), "{to:?}");
    }
    for (a, b) in [
        ("a", "a"),
        ("a", "A/b"),
        ("a/b", "a"),
        ("Straße", "STRASSE"),
        ("Café", "cafe\u{301}"),
        ("A/one", "a/two"),
    ] {
        let rows = json!([
            mapping(&format!("Resources/{a}")),
            mapping(&format!("Resources/{b}"))
        ]);
        assert!(declare(app, rows).is_err(), "{a} and {b}");
    }
}

#[test]
fn refuses_links_secrets_special_files_and_recursive_output() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let source = app.join("runtime");
    fs::create_dir(&source).unwrap();
    symlink(&source, app.join("alias")).unwrap();
    fs::write(source.join("file"), b"x").unwrap();
    assert!(declare(app, json!([{"from":"alias/file","to":"Resources/demo"}])).is_err());
    let rows = json!([mapping("Resources/demo")]);
    let resources = declare(app, rows).unwrap();
    assert!(resources.check_output(&app.join("alias/new/out")).is_err());
    if app.join("RUNTIME").is_dir() {
        assert!(resources.check_output(&app.join("RUNTIME/out")).is_err());
    }
    assert!(resources.check_output(&app.join("build")).is_ok());
    assert!(resources.stage(&source).is_err());
    for name in [
        ".env.local",
        "credentials.json",
        "secrets.slot0.json",
        "private.p8",
    ] {
        let secret = source.join(name);
        fs::write(&secret, b"").unwrap();
        assert!(plan(app, true).is_err(), "{name}");
        fs::remove_file(secret).unwrap();
    }
    let link = source.join("link");
    fs::hard_link(app.join("app.json"), &link).unwrap();
    assert!(plan(app, true).is_err());
    fs::remove_file(&link).unwrap();
    let socket = std::os::unix::net::UnixListener::bind(&link).unwrap();
    assert!(plan(app, true).is_err());
    drop(socket);
    fs::remove_file(&link).unwrap();
    symlink(app, &link).unwrap();
    assert!(plan(app, true).is_err());
}

#[test]
fn staging_refuses_source_substitution_and_existing_destinations() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let output = app.join("Contents/Resources");
    fs::create_dir_all(&output).unwrap();
    let contents = output.parent().unwrap();
    let file = app.join("runtime");
    fs::write(&file, b"file").unwrap();
    let resources = declare(app, json!([mapping("Resources/demo")])).unwrap();
    let destination = output.join("demo");
    let alias = output.join("STRASSE");
    fs::write(&alias, b"preserve").unwrap();
    let other = declare(app, json!([mapping("Resources/Straße")])).unwrap();
    assert!(other.stage(contents).is_err());
    assert_eq!(fs::read(&alias).unwrap(), b"preserve");
    fs::write(&destination, b"keep").unwrap();
    assert!(resources.stage(contents).is_err());
    assert_eq!(fs::read(&destination).unwrap(), b"keep");
    fs::remove_file(&destination).unwrap();
    symlink(app, &destination).unwrap();
    let nested = declare(app, json!([mapping("Resources/demo/escape")])).unwrap();
    assert!(nested.stage(contents).is_err());
    assert!(!app.join("escape").exists());
    fs::remove_file(&destination).unwrap();
    fs::write(&file, b"changed").unwrap();
    assert!(resources.stage(contents).is_err());
    assert!(!destination.exists());
    fs::remove_file(&file).unwrap();
    symlink(app.join("app.json"), &file).unwrap();
    assert!(resources.stage(contents).is_err());
    assert!(!destination.exists());
}

fn executable() -> Vec<u8> {
    with_command(0xc, 24, "/usr/lib/libSystem.B.dylib")
}

// A thin arm64 MH_EXECUTE with a macOS build version, LC_MAIN and the system loader.
fn with_command(cmd: u32, offset: usize, name: &str) -> Vec<u8> {
    let size = match cmd {
        0x19 => 72 + 80,
        _ => (offset + name.len() + 1).next_multiple_of(8) as u32,
    };
    let mut words = vec![0xfeed_facfu32, 0x0100_000c, 0, 2, 4, 80 + size, 0, 0];
    words.extend([0x32, 24, 1, 14 << 16, 0, 0]);
    words.extend([0x8000_0028, 24, 112 + size, 0, 0, 0]);
    words.extend([cmd, size]);
    let mut bytes: Vec<u8> = words.into_iter().flat_map(u32::to_le_bytes).collect();
    bytes.resize(80 + size as usize, 0);
    if cmd == 0x19 {
        bytes[80 + 64] = 1; // nsects
    } else if !name.is_empty() {
        bytes[80 + 8] = offset as u8;
    }
    let start = 80 + offset;
    bytes[start..start + name.len()].copy_from_slice(name.as_bytes());
    bytes.extend([0xe_u32, 32, 12].into_iter().flat_map(u32::to_le_bytes));
    bytes.extend_from_slice(b"/usr/lib/dyld");
    bytes.resize(116 + size as usize, 0);
    bytes
}

#[test]
fn seeded_macos_helper_is_one_executable_beside_ordinary_resources() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let contents = app.join("Contents");
    fs::create_dir_all(contents.join("Resources")).unwrap();
    let file = app.join("runtime");
    let bytes = executable();
    fs::write(&file, &bytes).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(app.join("notes"), "data").unwrap();
    let helper = mapping("Helpers/speech-tool");
    let rows = json!([helper, {"from":"notes","to":"Resources/speech-tool"}]);
    let bundle = declare(app, rows.clone()).unwrap();
    assert_eq!(bundle.helper(), Some(Path::new("Helpers/speech-tool")));
    bundle.stage(&contents).unwrap();
    let copy = contents.join("Helpers/speech-tool");
    assert_eq!(fs::read(&copy).unwrap(), bytes);
    assert_eq!(copy.metadata().unwrap().permissions().mode() & 0o777, 0o755);
    assert_eq!(
        fs::read(contents.join("Resources/speech-tool")).unwrap(),
        b"data"
    );
    assert!(bundle.stage(&contents).is_err());
    for to in [
        "Helpers/",
        "Helpers/a/b",
        "Helpers/..",
        "Helpers/../MacOS/tool",
        "Helpers/.hidden",
        "Helpers/exact-mcp",
        "Helpers/Exact-MCP",
    ] {
        assert!(declare(app, json!([mapping(to)])).is_err(), "{to}");
    }
    assert!(declare(app, json!([helper, mapping("Helpers/second")])).is_err());
    let relayed = app.join("Relayed");
    fs::create_dir_all(relayed.join("Resources")).unwrap();
    fs::create_dir(relayed.join("Helpers")).unwrap();
    fs::write(relayed.join("Helpers/exact-mcp"), "relay").unwrap();
    bundle.stage(&relayed).unwrap();
    assert_eq!(
        fs::read(relayed.join("Helpers/exact-mcp")).unwrap(),
        b"relay"
    );
    assert_eq!(
        fs::read(relayed.join("Helpers/speech-tool")).unwrap(),
        bytes
    );
    let other = app.join("Other");
    fs::create_dir_all(other.join("Resources")).unwrap();
    fs::write(&file, "changed").unwrap();
    assert!(bundle.stage(&other).is_err());
    assert!(!other.join("Helpers/speech-tool").exists());
    assert_eq!(fs::read(copy).unwrap(), bytes);
    fs::remove_file(&file).unwrap();
    fs::create_dir(&file).unwrap();
    assert!(declare(app, rows).is_err());
}

#[test]
fn seeded_macos_helper_refuses_incompatible_code() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let file = app.join("runtime");
    let bytes = executable();
    fs::write(&file, &bytes).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    let rows = json!([mapping("Helpers/tool")]);
    assert!(declare(app, rows.clone()).is_err());
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    declare(app, rows).unwrap();
    for (offset, value) in [
        (0, 0),
        (4, 7),
        (12, 6),
        (20, 105),
        (40, 2),
        (46, 15),
        (56, 0),
        (88, 255),
        (104, b'@'),
    ] {
        let mut bad = bytes.clone();
        bad[offset] = value;
        fs::write(&file, bad).unwrap();
        let err = plan(app, true).err().expect("bad helper admitted");
        assert!(
            err.contains("host.macos.resources[0].from") && err.matches("runtime").count() == 1,
            "{offset}: {err}"
        );
    }
}

#[cfg(target_os = "macos")]
#[test]
fn seeded_macos_helper_needs_a_signed_direct_build_even_before_it_exists() {
    use crate::{build::build_or_stamp_dev_host, build_app, MacosBuildOptions};
    use exact_toolchain_api::DistributionProfile::AppStore;

    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let entry = app.join("app.contract");
    fs::write(&entry, "component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let tool = app.join("runtime");
    let rows = json!([mapping("Helpers/speech")]);
    assert!(declare(app, rows).is_err());
    // An invalid output keeps a regression from starting the native compiler.
    let build = |release, unsigned, profile| {
        build_app(
            app,
            &MacosBuildOptions {
                release,
                unsigned,
                profile,
                out_dir: Some(entry.clone()),
                ..Default::default()
            },
        )
        .unwrap_err()
    };
    for present in [false, true] {
        if present {
            fs::write(&tool, executable()).unwrap();
            fs::set_permissions(&tool, fs::Permissions::from_mode(0o755)).unwrap();
        }
        for error in [
            build(false, false, None),
            build(true, true, None),
            build(true, false, Some(AppStore)),
            build_or_stamp_dev_host(app, &entry).unwrap_err(),
        ] {
            assert!(
                error.contains("--release --profile direct without --unsigned"),
                "{error}"
            );
        }
    }
}

#[test]
fn seeded_macos_helper_checks_loader_libraries_and_sections() {
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let file = app.join("runtime");
    fs::write(&file, executable()).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    declare(app, json!([mapping("Helpers/tool")])).unwrap();
    let check = |cmd, offset, name| {
        fs::write(&file, with_command(cmd, offset, name)).unwrap();
        plan(app, true).map(|_| ())
    };
    for cmd in [0xc, 0x8000_0018, 0x8000_001f, 0x20, 0x8000_0023] {
        check(cmd, 24, "/usr/lib/libSystem.B.dylib").unwrap();
        for name in ["@rpath/lib.dylib", "/usr/lib/../local/lib/foo.dylib"] {
            assert!(
                check(cmd, 24, name).unwrap_err().contains("helper loads"),
                "{cmd:x}"
            );
        }
    }
    for name in ["__entitlements", "__ents_der"] {
        assert!(check(0x19, 72, name).unwrap_err().contains("entitlements"));
    }
    for cmd in [0x24, 0x25, 0x2f, 0x30] {
        assert!(check(cmd, 8, "").unwrap_err().contains("unexpected"));
    }
    check(0x8000_001c, 12, "/usr/lib/swift").unwrap();
    for (cmd, name) in [(0x27, "DYLD_LIBRARY_PATH=/opt"), (5, "")] {
        assert!(check(cmd, 12, name).is_err(), "{cmd:x} {name}");
    }
    let mut missing = executable();
    let loader = missing.len() - 4 - 32;
    let mut custom = missing.clone();
    custom[loader + 12..loader + 25].copy_from_slice(b"/opt/lib/dyld");
    // LC_RPATH has the same layout and leaves the command table well formed.
    missing[loader..loader + 4].copy_from_slice(&0x8000_001cu32.to_le_bytes());
    let duplicate = with_command(0xe, 12, "/usr/lib/dyld");
    for bytes in [missing, duplicate, custom] {
        fs::write(&file, bytes).unwrap();
        let error = plan(app, true).err().expect("invalid loader admitted");
        assert!(error.contains("LC_LOAD_DYLINKER"), "{error}");
    }
}

#[test]
fn seeded_macos_helper_inspection_stops_after_the_commands_and_checks_identity() {
    use std::io::Seek;
    let tmp = tempfile::tempdir().unwrap();
    let app = tmp.path();
    let path = app.join("runtime");
    let mut bytes = executable();
    let size = 2u32 << 20;
    bytes[64..68].copy_from_slice(&(size - 4).to_le_bytes());
    fs::write(&path, bytes).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    let mut file = fs::File::options()
        .read(true)
        .write(true)
        .open(&path)
        .unwrap();
    file.set_len(size.into()).unwrap();
    let mut bundle = declare(app, json!([mapping("Helpers/tool")])).unwrap();
    let tree = &mut bundle.rows[0].1;
    tree.helper_header(&file).unwrap();
    assert_eq!(file.stream_position().unwrap(), 168);
    // Change only the recorded command so both file identity checks still pass.
    tree.header.as_mut().unwrap()[32] ^= 1;
    let contents = app.join("Contents");
    fs::create_dir_all(contents.join("Resources")).unwrap();
    assert!(bundle
        .stage(&contents)
        .unwrap_err()
        .contains("source changed"));
    file.rewind().unwrap();
    file.set_len(u64::from(size) + 1).unwrap();
    let error = bundle.rows[0].1.helper_header(&file).unwrap_err();
    assert!(error.to_string().contains("changed"), "{error}");
    let mut bytes = executable();
    bytes[20..24].copy_from_slice(&u32::MAX.to_le_bytes());
    fs::write(path, bytes).unwrap();
    assert!(plan(app, true).err().unwrap().contains("1 MiB"));
}
