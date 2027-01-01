use super::*;

fn namespace(flags: &str) -> Result<String> {
    let source = fs::read_to_string(root().join("apple/src/kept_folder.rs")).unwrap();
    let guard = source.split_once("use core_foundation").unwrap().0;
    let start = source.find("if cfg!(").unwrap();
    let tail = &source[start..];
    let end = tail[..tail.find(".join(namespace)").unwrap()]
        .rfind('}')
        .unwrap()
        + 1;
    let policy = &tail[..end];
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.rs");
    fs::write(
        &main,
        format!("{guard}\nfn main() {{ let name = {policy}; println!(\"{{name}}\"); }}"),
    )
    .unwrap();
    let executable = dir.path().join("namespace");
    let mut command = std::process::Command::new("rustc");
    command
        .arg(&main)
        .arg("-o")
        .arg(&executable)
        .args(["--cfg", "exact_kept_mutations"]);
    for flag in [
        "exact_ios_development",
        "exact_core_development",
        "exact_preview_clock",
        "exact_kept_release",
    ] {
        if flags.contains(flag) {
            command.args(["--cfg", flag]);
        }
    }
    let built = command.output().unwrap();
    if !built.status.success() {
        return Err(String::from_utf8_lossy(&built.stderr).into_owned().into());
    }
    let output = std::process::Command::new(executable).output().unwrap();
    assert!(output.status.success());
    Ok(String::from_utf8(output.stdout).unwrap().trim().into())
}

fn mac_folders(piece: &str) {
    let flags = |development| {
        let plan = CoreArchivePlan {
            target: "aarch64-apple-darwin".into(),
            catalogue: "rust-native".into(),
            piece: piece.into(),
            appkit_host: true,
            development,
            kept_mutations: true,
            ..Default::default()
        };
        if piece == "session" {
            core_archive_recipe("out", &plan, (!development).then_some("links.rs"))
                .unwrap()
                .join(" ")
        } else {
            origin_product::target_flags(&plan).join(" ")
        }
    };
    assert_eq!(namespace(&flags(false)).unwrap(), "Exact");
    assert_eq!(
        namespace(&flags(true)).unwrap(),
        "Exact Development",
        "{piece}"
    );
}

#[test]
fn kept_mac_single_app_development_folder_is_separate() {
    mac_folders("session");
}
#[test]
fn kept_mac_collection_development_folder_is_separate() {
    mac_folders("origin");
}
#[test]
fn kept_mac_account_development_folder_is_separate() {
    mac_folders("account-origin");
}

fn kept_account() -> (tempfile::TempDir, origin::Origin) {
    let app = account_app(true);
    let path = app.path().join("app.contract");
    let source = fs::read_to_string(&path).unwrap().replace(
        "component Notebook:",
        "component Notebook:\n  mutation bought as shape string keep 5m for some(\"owner\")",
    );
    fs::write(&path, source).unwrap();
    let (_, origin) = origin::compile_for_build(
        None,
        &path,
        origin::Target::Standalone(app.path(), false),
        false,
        |errors| contract::format_compile_errors(&errors).into(),
    )
    .unwrap();
    (app, origin.unwrap())
}

#[test]
fn kept_ios_account_archive_installs_storage() {
    let (_app, origin) = kept_account();
    let account = origin_product::account_archive(
        "rust-native",
        origin.archive,
        &origin,
        &Default::default(),
    );
    for development in [false, true] {
        let (_, args) = delivery::archive_command(
            catalogue::target(true),
            "account-origin",
            Some(account),
            development,
        )
        .unwrap();
        installed_folder(&args, development);
    }
}

#[test]
fn kept_ios_collection_archive_installs_storage() {
    let (app, origin) = kept_account();
    for development in [false, true] {
        let (_, args) = origin_product::command(
            app.path(),
            (catalogue::target(true), development),
            ("rust-native", "inputs"),
            (false, origin.archive, &Default::default()),
        )
        .unwrap();
        installed_folder(&args, development);
    }
}

#[test]
fn kept_ios_development_archive_installs_storage() {
    let (_, args) =
        delivery::archive_command(catalogue::target(true), "development", None, true).unwrap();
    installed_folder(&args, true);
}

fn installed_folder(args: &[String], development: bool) {
    let flags = args.join(" ");
    assert!(flags.contains("exact_kept_mutations"), "{args:?}");
    assert_eq!(
        namespace(&flags).unwrap(),
        if development {
            "Exact Development"
        } else {
            "Exact"
        }
    );
}

#[test]
fn kept_archive_without_build_identity_fails() {
    let plan = CoreArchivePlan {
        target: "aarch64-apple-darwin".into(),
        catalogue: "rust-native".into(),
        piece: "session".into(),
        appkit_host: true,
        development: true,
        kept_mutations: true,
        ..Default::default()
    };
    let flags = core_archive_recipe("out", &plan, None).unwrap().join(" ");
    let omitted = flags.replace("exact_preview_clock", "omitted_preview_clock");
    let error = namespace(&omitted).unwrap_err().to_string();
    assert!(
        error.contains("require a development or release build identity"),
        "{error}"
    );
}
