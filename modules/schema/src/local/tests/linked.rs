use super::*;
use std::os::unix::fs::symlink;

/// `apps/scan` in a workspace that also has the module `shared/meter`.
fn workspace(root: &str) -> (App, PathBuf) {
    let app = App::new();
    app.file("work/package.json", root);
    app.file("work/apps/scan/app.json", r#"{"packages":["local/meter"]}"#);
    for place in ["work/shared/meter", "outside/meter"] {
        app.file(
            &format!("{place}/module.contract"),
            "module:\n  read level() -> number\n",
        );
        app.file(
            &format!("{place}/web/index.mjs"),
            "export const level = () => 1",
        );
    }
    fs::create_dir(app.0.join("work/apps/scan/modules")).unwrap();
    let scan = app.0.join("work/apps/scan").canonicalize().unwrap();
    (app, scan)
}

fn link(scan: &Path, target: &str) {
    let link = scan.join("modules/meter");
    if link.is_symlink() {
        fs::remove_file(&link).unwrap();
    }
    symlink(target, link).unwrap();
}

#[test]
fn a_module_can_be_a_link_into_the_apps_npm_workspace() {
    for root in [
        r#"{"workspaces":["apps/*"]}"#,
        r#"{"workspaces":{"packages":["./apps/scan/"]}}"#,
    ] {
        let (_files, scan) = workspace(root);
        link(&scan, "../../../shared/meter");
        let schema = load(&scan, "local/meter", Target::Web).unwrap();
        assert_eq!(
            schema.slices[0].adapter_sources(Target::Web).unwrap(),
            ["web/index.mjs"]
        );
        // The hosts and the watchers know the files by their names in the app.
        let files = inputs(&scan, "local/meter").unwrap();
        for file in ["module.contract", "web/index.mjs"] {
            assert!(
                files.contains(&scan.join("modules/meter").join(file)),
                "{files:?}"
            );
        }
    }
}

#[test]
fn a_linked_module_stays_in_the_workspace() {
    const LINK: &str = "can be a link only to a module in the app's npm workspace";
    let refused = |scan: &Path, why: &str| {
        let error = load(scan, "local/meter", Target::Web).unwrap_err();
        assert!(error.contains(why), "{error}");
    };
    let (files, scan) = workspace(r#"{"workspaces":["apps/*","!apps/other"]}"#);
    files.file("module.contract", "module:\n  read level() -> number\n");
    files.file(
        "work/module.contract",
        "module:\n  read level() -> number\n",
    );
    // Outside, also through a second link, and a folder that holds the app.
    symlink("../../outside/meter", files.0.join("work/shared/away")).unwrap();
    for target in [
        "../../../../outside/meter",
        "../../../shared/away",
        "../../..",
    ] {
        link(&scan, target);
        refused(&scan, LINK);
    }
    // The files of a linked module are no links.
    link(&scan, "../../../shared/meter");
    let entry = files.0.join("work/shared/meter/web/index.mjs");
    fs::remove_file(&entry).unwrap();
    symlink("../../../../outside/meter/web/index.mjs", &entry).unwrap();
    refused(&scan, "expected a regular file or directory");

    // `App` reuses one folder in each thread.
    drop(files);

    // A repository or a workspace of other apps shares nothing with this one.
    for root in [
        "{}",
        r#"{"workspaces":["tools/*"]}"#,
        r#"{"workspaces":["apps/*","!apps/scan"]}"#,
    ] {
        let (files, scan) = workspace(root);
        fs::create_dir(files.0.join("work/.git")).unwrap();
        link(&scan, "../../../shared/meter");
        refused(&scan, LINK);
    }
}

#[test]
fn swift_library_link_tracks_sources_and_resources_in_the_workspace() {
    let (files, scan) = workspace(r#"{"workspaces":["apps/*"]}"#);
    files.file(
        "work/apps/scan/modules/meter/module.contract",
        "module:\n  read level() -> number\n",
    );
    files.file(
        "work/apps/scan/modules/meter/apple/Meter.swift",
        "import TypingCore",
    );
    let sdk = scan.join("modules/meter/apple/SDK");
    fs::create_dir(&sdk).unwrap();
    let write = |name: &str, value| files.file(&format!("work/Packages/TypingCore/{name}"), value);
    write("Package.swift", "// swift-tools-version: 6.0");
    let source = "Sources/TypingCore/Kana.swift";
    let resource = "Sources/TypingCore/Rules.txt";
    write(source, "let rule = 1");
    write(resource, "kana");
    let product = sdk.join("TypingCore");
    symlink("../../../../../../Packages/TypingCore", &product).unwrap();
    let receipt = |target| release_for(&scan, target, "scan", &["local/meter"]).unwrap();
    let ios = receipt(Target::Ios);
    let mac = receipt(Target::Macos);
    let inputs = inputs(&scan, "local/meter").unwrap();
    for name in [source, resource] {
        assert!(inputs.contains(&product.join(name)));
    }
    write(".build/output", "ignored");
    ios.check(&receipt(Target::Ios)).unwrap();
    write(source, "let rule = 2");
    assert!(ios.check(&receipt(Target::Ios)).is_err());
    assert!(mac.check(&receipt(Target::Macos)).is_err());
    write(source, "let rule = 1");
    ios.check(&receipt(Target::Ios)).unwrap();
    write(resource, "updated");
    assert!(ios.check(&receipt(Target::Ios)).is_err());
    assert!(mac.check(&receipt(Target::Macos)).is_err());
    assert!(load(&scan, "local/meter", Target::Ios).is_ok());
    let bounded = inputs_within(&scan, "local/meter", Some(&scan)).unwrap();
    assert!(!bounded.contains(&product.join(source)));
    files.file("work/package.json", "{}");
    let error = load(&scan, "local/meter", Target::Ios).unwrap_err();
    assert!(error.contains("workspace"), "{error}");
}

#[test]
fn platform_swift_links_obey_the_check_boundary() {
    let (files, scan) = workspace(r#"{"workspaces":["apps/*"]}"#);
    files.file(
        "work/apps/scan/modules/meter/module.contract",
        "module:\n  read level() -> number\n",
    );
    files.file("work/Packages/TypingCore/Package.swift", "");
    files.file("work/Packages/TypingCore/Kana.swift", "");
    let package = files.0.join("work/Packages/TypingCore");
    for target in [Target::Ios, Target::Macos] {
        let platform = target.as_str();
        files.file(
            &format!("work/apps/scan/modules/meter/{platform}/Meter.swift"),
            "import TypingCore",
        );
        let sdk = scan.join("modules/meter").join(platform).join("SDK");
        fs::create_dir(&sdk).unwrap();
        let product = sdk.join("TypingCore");
        symlink(&package, &product).unwrap();
        let read = |bound| {
            Workspace::read_within(&scan, "local/meter", &[target], bound).map(|(_, paths)| paths)
        };
        assert!(read(None).unwrap().contains(&product.join("Kana.swift")));
        let error = read(Some(&scan)).unwrap_err();
        assert!(
            error.contains(&product.display().to_string()) && error.contains("workspace"),
            "{error}"
        );
        fs::remove_file(&product).unwrap();
        let internal = scan.join(platform).join("TypingCore");
        symlink(&internal, &product).unwrap();
        assert_eq!(read(Some(&scan)).unwrap_err(), error);
        fs::create_dir_all(&internal).unwrap();
        assert_eq!(read(Some(&scan)).unwrap_err(), error);
        let manifest = internal.join("Package.swift");
        symlink(package.join("Package.swift"), &manifest).unwrap();
        assert_eq!(read(Some(&scan)).unwrap_err(), error);
        fs::remove_file(&manifest).unwrap();
        fs::write(&manifest, "").unwrap();
        assert!(read(Some(&scan))
            .unwrap()
            .contains(&product.join("Package.swift")));
    }
}
