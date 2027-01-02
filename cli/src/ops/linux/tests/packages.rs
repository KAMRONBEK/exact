//! What a Debian package holds and installs for the parts of its app.
#[cfg(target_os = "linux")]
use super::super::{api, copy_fonts, debian};
use super::super::{compile, debian_dependencies, package::canvas_dependency};

#[test]
fn seeded_a_package_with_an_iframe_installs_its_library() {
    let dir = tempfile::tempdir().unwrap();
    for (view, page) in [
        (r#"text "Hello""#, false),
        (r#"iframe "data:text/html,Hello" sandbox="""#, true),
    ] {
        let source = format!("component App:\n  view:\n    column:\n      {view}\n");
        std::fs::write(dir.path().join("app.contract"), source).unwrap();
        let (app, plan, _) = compile(dir.path(), false, None).unwrap();
        let depends = debian_dependencies(&app, &plan, false);
        for package in ["libwebkitgtk-6.0-4", "bubblewrap", "xdg-dbus-proxy"] {
            assert_eq!(depends.contains(package), page, "{depends}");
        }
    }
}

#[test]
fn a_package_installs_alsa_only_for_a_canvas_that_plays_sound() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(canvas_dependency(dir.path()).unwrap(), None);
    for (needed, package) in [
        ("libvulkan.so.1", None),
        ("libasound.so.2", Some("libasound2t64")),
    ] {
        let names = format!("\x7fELF\0{needed}\0libc.so.6\0");
        std::fs::write(dir.path().join("surface.so"), names).unwrap();
        assert_eq!(canvas_dependency(dir.path()).unwrap(), package);
    }
}

#[cfg(target_os = "linux")]
#[test]
fn seeded_a_package_holds_the_files_of_its_fonts() {
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};
    let folder = tempfile::tempdir().unwrap();
    let [root, made, open] = ["app", "made", "open"].map(|name| folder.path().join(name));
    let font = include_bytes!("../../../../../layout/corpus/data/flow-square.ttf");
    let file = "assets/fonts/Square.ttf";
    fs::create_dir_all(root.join("assets/fonts")).unwrap();
    fs::create_dir(&made).unwrap();
    fs::write(root.join(file), font).unwrap();
    let manifest = r#"{"app":{"id":"org.example.board","name":"Board"}}"#;
    fs::write(root.join("app.json"), manifest).unwrap();
    let source = format!(
        "font \"Board\" = \"{file}\"\ncomponent App:\n  view:\n    text \"Hello\" font-family=\"Board, serif\"\n"
    );
    fs::write(root.join("app.contract"), source).unwrap();
    let (app, plan, _) = compile(&root, false, None).unwrap();
    copy_fonts(&root, &plan, &made).unwrap();
    // The files that a build makes under a strict umask.
    for name in ["app", "app.exact"] {
        fs::write(made.join(name), name).unwrap();
        fs::set_permissions(made.join(name), fs::Permissions::from_mode(0o700)).unwrap();
    }
    let package = debian(&made, &app, "1", "libc6", &plan).unwrap();
    let mut unpack = Command::new("dpkg-deb");
    let unpack = unpack.arg("--raw-extract").args([&package, &open]).status();
    assert!(unpack.unwrap().success());
    let lib = open.join("usr/lib/org.example.board");
    assert_eq!(fs::read(lib.join(file)).unwrap(), font);
    let mode = |name: &str| lib.join(name).metadata().unwrap().permissions().mode() & 0o777;
    assert_eq!(["", "app", "assets/fonts"].map(mode), [0o755; 3]);
    assert_eq!(["app.exact", file].map(mode), [0o644; 2]);
}

#[cfg(target_os = "linux")]
#[test]
fn seeded_only_a_package_with_an_iframe_lets_its_app_start_a_sandbox() {
    use std::{fs, os::unix::fs::PermissionsExt, process::Command};
    let made = tempfile::tempdir().unwrap();
    let made = made.path();
    let manifest = r#"{"app":{"id":"org.example.notes","name":"Notes"}}"#;
    fs::write(made.join("app.json"), manifest).unwrap();
    for file in ["app", "app.exact"] {
        fs::write(made.join(file), file).unwrap();
    }
    for (name, view, page) in [
        ("plain", r#"text "Hello""#, false),
        ("page", r#"iframe "data:text/html,Hello" sandbox="""#, true),
    ] {
        let source = format!("component App:\n  view:\n    column:\n      {view}\n");
        fs::write(made.join("app.contract"), source).unwrap();
        let (app, plan, _) = compile(made, false, None).unwrap();
        let package = debian(made, &app, "1", "libc6", &plan).unwrap();
        let root = made.join(name);
        let mut unpack = Command::new("dpkg-deb");
        let unpack = unpack.arg("--raw-extract").args([&package, &root]).status();
        assert!(unpack.unwrap().success());
        let load = root.join("DEBIAN/postinst");
        assert_eq!((root.join("etc").exists(), load.exists()), (page, page));
        if !page {
            continue;
        }
        let read = |file: &str| fs::read_to_string(root.join(file)).unwrap();
        // The kernel applies the profile to this program alone, and it only allows the namespace.
        let program = "/usr/lib/org.example.notes/app";
        assert!(root.join(&program[1..]).is_file());
        let file = "/etc/apparmor.d/org.example.notes";
        let profile = read(&file[1..]);
        let rules =
            format!("\nprofile org.example.notes {program} flags=(unconfined) {{\n  userns,\n}}\n");
        assert!(profile.ends_with(&rules), "{profile}");
        assert_eq!(read("DEBIAN/conffiles"), format!("{file}\n"));
        assert!(read("DEBIAN/postinst").contains(&format!("apparmor_parser -r -T -W {file} ")));
        assert_eq!(load.metadata().unwrap().permissions().mode() & 0o777, 0o755);
        // Compile the profile where the system has AppArmor, without loading it.
        let parsed = Command::new("/usr/sbin/apparmor_parser")
            .args(["--skip-kernel-load", "--skip-cache", "--names"])
            .arg(root.join(&file[1..]))
            .output();
        if let Ok(parsed) = parsed {
            assert_eq!(parsed.stdout, b"org.example.notes\n", "{parsed:?}");
        }
    }
}

#[cfg(target_os = "linux")]
#[test]
fn seeded_a_package_holds_the_library_of_its_surfaces() {
    use std::{fs, process::Command};
    let made = tempfile::tempdir().unwrap();
    let made = made.path();
    let manifest = r#"{"app":{"id":"org.example.meter","name":"Meter"}}"#;
    fs::write(made.join("app.json"), manifest).unwrap();
    let source = "component App:\n  view:\n    text \"Hello\"\n";
    fs::write(made.join("app.contract"), source).unwrap();
    for file in ["app", "app.exact", api::surfaces::FILE] {
        fs::write(made.join(file), file).unwrap();
    }
    let (mut app, plan, _) = compile(made, false, None).unwrap();
    for surfaces in [false, true] {
        app.surfaces = surfaces.then(|| api::surfaces::Surfaces {
            names: ["meter".to_owned()].into(),
            sha256: String::new(),
            models: false,
        });
        let depends = debian_dependencies(&app, &plan, false);
        assert_eq!(depends.contains("libvulkan1"), surfaces);
        let package = debian(made, &app, "1", &depends, &plan).unwrap();
        let list = Command::new("dpkg-deb").arg("-c").arg(package).output();
        let list = String::from_utf8(list.unwrap().stdout).unwrap();
        let held = list.contains("./usr/lib/org.example.meter/surface.so\n");
        assert_eq!(held, surfaces, "{list}");
    }
}
