//! Compile-matrix invariants and W1 seeds for `exact-scene`, shipping `#![no_std]`
//! `exact-apple-session`, and cross-OS `exact-apple-tool` (`LLP 1224.000` D1).

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("scene sits under workspace root")
        .to_path_buf()
}

/// A folder inside the build folder of this run, which an hourly row has for itself.
fn check_target_dir(name: &str) -> PathBuf {
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map_or_else(|| repo_root().join("target"), |dir| repo_root().join(dir));
    target.join("cfg-matrix").join(name)
}

#[test]
fn both_scene_packages_track_the_same_generator_relative_to_their_roots() {
    let out = Command::new(env!("CARGO"))
        .current_dir(repo_root())
        .args(["metadata", "--offline", "--no-deps", "--format-version", "1"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let metadata: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let generator = |name: &str| {
        let package =
            metadata["packages"].as_array().unwrap().iter().find(|p| p["name"] == name).unwrap();
        let root = Path::new(package["manifest_path"].as_str().unwrap()).parent().unwrap();
        let build = package["targets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["kind"][0] == "custom-build")
            .unwrap();
        let script = fs::canonicalize(build["src_path"].as_str().unwrap()).unwrap();
        assert!(
            script.starts_with(root.canonicalize().unwrap()),
            "{name} can reuse another checkout's build script because {} is outside its package",
            script.display()
        );
        script
    };
    assert_eq!(generator("exact-scene"), generator("exact-scene-images"));
}

#[test]
fn seeded_exact_canvas_images_without_typography_fails_closed() {
    let root = repo_root();
    let out = Command::new("cargo")
        .current_dir(&root)
        .args(["check", "--offline", "--lib", "-p", "exact-scene", "--target-dir"])
        .arg(check_target_dir("images-no-typo"))
        .env("RUSTFLAGS", "--cfg exact_canvas_images")
        .output()
        .expect("spawn cargo check");
    assert!(!out.status.success(), "standalone --cfg exact_canvas_images must fail closed");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("exact_canvas_images requires exact_typography"),
        "expected explicit compile_error!, got:\n{stderr}"
    );
}

#[test]
fn exact_canvas_images_with_typography_compiles_cleanly() {
    let root = repo_root();
    let out = Command::new("cargo")
        .current_dir(&root)
        .args(["check", "--offline", "--lib", "-p", "exact-scene", "--target-dir"])
        .arg(check_target_dir("images-typo"))
        .env("RUSTFLAGS", "--cfg exact_canvas_images --cfg exact_typography")
        .output()
        .expect("spawn cargo check");
    assert!(
        out.status.success(),
        "paired exact_canvas_images + exact_typography failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );
}

/// The selection of an Android app with a `:hover` block and only literal colours. The unit tests
/// of the engine list the scene's sparse tables under conditions of their own.
#[test]
fn a_hover_look_without_colour_roles_or_a_text_language_compiles() {
    literal_paint("hover_look")
}

#[test]
fn a_focus_look_needs_no_other_sparse_table() {
    literal_paint("focus_look")
}

#[test]
fn platform_paint_needs_no_other_sparse_table() {
    literal_paint("platform_paint")
}

fn literal_paint(feature: &str) {
    let out = Command::new("cargo")
        .current_dir(repo_root())
        .args(["check", "--offline", "--lib", "--profile", "test", "-p", "exact-core-engine"])
        .arg("--target-dir")
        .arg(check_target_dir(&format!("{feature}-literal")))
        .env("RUSTFLAGS", format!("--cfg exact_no_scene_colours --cfg exact_{feature}"))
        .output()
        .expect("spawn cargo check");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn fixed_scenes_without_choice_keys_skip_the_reader() {
    for flags in ["--cfg exact_core_product", ""] {
        let dir = check_target_dir("choice-selection");
        let out = Command::new(env!("CARGO"))
            .current_dir(repo_root())
            .args(["build", "--offline", "--lib", "-p", "exact-scene", "-p", "exact-scene-images"])
            .arg("--target-dir")
            .arg(&dir)
            .env("RUSTFLAGS", flags)
            .output()
            .unwrap();
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        for file in ["libexact_scene.d", "libexact_scene_images.d"] {
            let inputs = fs::read_to_string(dir.join("debug").join(file)).unwrap();
            assert!(
                !inputs.replace('\\', "/").contains("src/choices.rs"),
                "{file} with flags {flags:?}"
            );
        }
    }
}

#[test]
fn hosted_ios_scene_catalogues_compile_without_native_tables() {
    let out = Command::new("cargo")
        .current_dir(repo_root())
        .args([
            "check",
            "--offline",
            "--locked",
            "--lib",
            "--target",
            "aarch64-apple-ios",
            "-p",
            "exact-scene",
            "-p",
            "exact-scene-images",
            "--target-dir",
        ])
        .arg(check_target_dir("ios-hosted"))
        .env("RUSTFLAGS", "-D warnings")
        .output()
        .expect("check hosted iOS scenes");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn shipping_ios_no_std_session_and_apple_tool_compile_without_warnings() {
    let root = repo_root();
    let targets = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
        .expect("spawn rustup target list");
    assert!(targets.status.success(), "rustup target list failed");
    let installed = String::from_utf8_lossy(&targets.stdout);
    assert!(
        installed.lines().any(|line| line.trim() == "aarch64-apple-ios"),
        "aarch64-apple-ios target must be installed to verify the shipping no_std cell (fail-closed, never skip)"
    );

    let plan =
        contract::compile_path(&root.join("apps/hello/app.contract")).expect("compile apps/hello");
    let links_src = exact_core_link::emit(&plan).expect("emit hello links");
    let links_path =
        std::env::temp_dir().join(format!("exact-llp1224-hello-links-{}.rs", std::process::id()));
    fs::write(&links_path, links_src).expect("write generated hello links");

    let out = Command::new("cargo")
        .current_dir(&root)
        .args([
            "check",
            "--offline",
            "--lib",
            "--target",
            "aarch64-apple-ios",
            "-p",
            "exact-apple-session",
            "--config",
            "profile.dev.panic=\"abort\"",
            "--target-dir",
        ])
        .arg(check_target_dir("ios-no-std"))
        .env("EXACT_CORE_LINKS", &links_path)
        .env("RUSTFLAGS", "--cfg exact_core_product --cfg exact_core_no_std -D warnings")
        .output()
        .expect("spawn cargo check for exact-apple-session");
    let _ = fs::remove_file(&links_path);
    assert!(
        out.status.success(),
        "shipping exact-apple-session iOS no_std failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let tool = Command::new("cargo")
        .current_dir(&root)
        .args(["check", "--offline", "--lib", "-p", "exact-apple-tool", "--target-dir"])
        .arg(check_target_dir("apple-tool-lib"))
        .env("RUSTFLAGS", "-D warnings")
        .output()
        .expect("spawn cargo check for exact-apple-tool");
    assert!(
        tool.status.success(),
        "exact-apple-tool --lib -D warnings failed:\n{}",
        String::from_utf8_lossy(&tool.stderr)
    );
}

/// The archives behind an iPhone app's window, for an app without native controls. The constructors
/// of a product are absent from the archives that the workspace checks.
#[test]
fn the_input_archives_of_an_iphone_app_compile() {
    let out = Command::new("cargo")
        .current_dir(repo_root())
        .args([
            "check",
            "--offline",
            "--locked",
            "--lib",
            "--target",
            "aarch64-apple-ios",
            "-p",
            "exact-apple-inputs",
            "-p",
            "exact-apple-shown",
            "--target-dir",
        ])
        .arg(check_target_dir("ios-inputs"))
        .env("RUSTFLAGS", "--cfg exact_core_product --cfg exact_core_dynamic")
        .output()
        .expect("check the input archives");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

/// The engine that `android/hybrid/build.sh` selects for an app with a `select`, a `checkbox`, a
/// `switch` or a range. The code that only a desktop window calls does not compile for Android.
/// A dialog must compile even when the app links no popovers.
#[test]
fn an_android_app_with_form_controls_compiles() {
    let target_dir = check_target_dir("android-forms");
    fs::create_dir_all(&target_dir).expect("create the build folder");
    fs::write(
        target_dir.join("app.forma"),
        "forma tints

dials
  hue: number = 295  in 0..360  step=1  runtime

theme
  ink = oklch(0.6 0.1 hue)
",
    )
    .expect("write the design");
    let plan = contract::compile_path_source(
        &target_dir.join("app.contract"),
        "component App:
  state on = false
  state level = 2
  state size = \"s\"
  view:
    column color=\"ink\":
      input type=\"checkbox\" bind=on aria-label=\"Checkbox\"
      input type=\"checkbox\" role=\"switch\" bind=on aria-label=\"Switch\"
      input type=\"range\" bind=level aria-label=\"Level\"
      select bind=size aria-label=\"Size\":
        option \"Small\" value=\"s\"
        option \"Large\" value=\"l\"
      button \"Open\" commandfor=\"menu\" command=\"show-modal\"
      dialog id=\"menu\" aria-label=\"Menu\" border-radius=0:
        text \"Menu\"
",
    )
    .expect("compile the form controls");
    let links = target_dir.join("core-links.rs");
    let source = exact_core_link::emit_android(&plan).expect("emit the links");
    fs::write(&links, source).expect("write the links");
    let out = Command::new("cargo")
        .current_dir(repo_root())
        .args([
            "check",
            "--offline",
            "--locked",
            "--lib",
            "--target",
            "aarch64-linux-android",
            "-p",
            "exact-android",
            "--features",
            "select,toggles",
            "--target-dir",
        ])
        .arg(&target_dir)
        .env("EXACT_CORE_LINKS", &links)
        .env(
            "RUSTFLAGS",
            "--cfg exact_core_product --cfg exact_native --cfg exact_android_canvas \
             --cfg exact_scene_admission --cfg exact_select_control --cfg exact_android_toggles \
             --cfg exact_control_label --cfg exact_android_slider --cfg exact_slider_text --cfg exact_dialogs",
        )
        .output()
        .expect("check the Android host with form controls");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn seeded_std_leak_in_ios_no_std_crate_is_refused() {
    let seed_src =
        std::env::temp_dir().join(format!("exact-llp1224-nostd-seed-{}.rs", std::process::id()));
    let seed_out =
        std::env::temp_dir().join(format!("exact-llp1224-nostd-seed-{}.rlib", std::process::id()));
    fs::write(
        &seed_src,
        "#![cfg_attr(exact_core_no_std, no_std)]\npub fn leaked() { let _ = std::cell::OnceCell::<u8>::new(); }\n",
    )
    .expect("write seed");
    let out = Command::new("rustc")
        .args([
            "--edition=2021",
            "--crate-type=lib",
            "--target=aarch64-apple-ios",
            "-C",
            "panic=abort",
            "--cfg",
            "exact_core_no_std",
            "-D",
            "warnings",
            "-o",
        ])
        .arg(&seed_out)
        .arg(&seed_src)
        .output()
        .expect("spawn rustc");
    let _ = fs::remove_file(&seed_src);
    let _ = fs::remove_file(&seed_out);
    assert!(!out.status.success(), "seeded std leak in no_std must fail");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("std"), "expected unresolved std error, got:\n{stderr}");
}

#[test]
fn fixed_products_refuse_unlinked_readers() {
    use exact_plan::code_links::*;
    // The tests compile their input plans, so keep the compiler’s
    // plan tables while omitting individual readers.
    let dir = check_target_dir("readers");
    fs::create_dir_all(&dir).unwrap();
    let links = dir.join("fixed.links");
    let plan = contract::compile("component App\n  view\n    view\n").unwrap();
    let mut selection = exact_core_link::emit_module_development(&plan, false, false).unwrap();
    for marker in [
        REQUEST_BODIES,
        LIVE_TIME,
        TRANSITIONS,
        OUT_OF_FLOW,
        DIALOG_ROWS,
        LAYOUT_READS,
        PANE_QUERIES,
        KEYFRAME_WIRE,
    ] {
        selection = selection.replace(marker, "");
    }
    selection = selection.replace("grid: true", "grid: false");
    for marker in [
        FIELD_DEFAULTS,
        FUNCTIONS,
        LIVE_READS,
        TIMEOUTS,
        DIALS,
        RUN_ROOM,
        KINDS,
        ".with_page()",
        "lower: exact_core_eval::lower",
        RESTORATION_STATE,
        SKIPPED_LISTS,
        KEPT_MUTATIONS,
    ] {
        selection.push_str(marker);
    }
    if fs::read_to_string(&links).ok().as_deref() != Some(&selection) {
        fs::write(&links, selection).unwrap();
    }
    for (packages, flags, count) in [
        (&["exact-core-plan", "exact-core-fetch", "exact-core-layout"][..], "", 8),
        // A reader may report a press without reporting a process exit.
        (
            &["exact-core-engine", "exact-scene"][..],
            "--cfg exact_native --cfg exact_dialogs --cfg exact_reader_links",
            3,
        ),
    ] {
        let out = Command::new("cargo")
            .current_dir(repo_root())
            .args(["test", "--offline", "--lib"])
            .args(packages.iter().flat_map(|&name| ["-p", name]))
            .arg("--target-dir")
            .arg(&dir)
            .args(["--", "fixed_reader", "snapshot_apply_refuses_invalid_press_feedback"])
            .env("RUSTFLAGS", flags)
            .env("EXACT_CORE_LINKS", &links)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        assert!(
            out.status.success() && stdout.matches(" ... ok").count() == count,
            "{stdout}\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
}

#[test]
fn a_fixed_line_colour_compiles_without_theme_modes() {
    let out = Command::new("cargo")
        .current_dir(repo_root())
        .args(["check", "--offline", "--lib", "-p", "exact-core", "--target-dir"])
        .arg(check_target_dir("fixed-line-colour"))
        .env_remove("EXACT_CORE_LINKS")
        .env("EXACT_ORIGIN_CODE", "flat+decoration-ink")
        .env("RUSTFLAGS", "--cfg exact_typography")
        .output()
        .expect("check an archive with line colours and no theme modes");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}

/// A game with a world compiles the linker beside the engine of its own plan.
#[test]
fn a_linker_compiles_beside_a_plan_without_view_timelines() {
    let plan = contract::compile_path(&repo_root().join("apps/hello/app.contract"))
        .expect("compile apps/hello");
    let dir = check_target_dir("linker-of-a-product");
    fs::create_dir_all(&dir).expect("make the target directory");
    let links = dir.join("core-links.rs");
    let source = exact_core_link::emit(&plan).expect("emit the links");
    assert!(!source.contains("named view timelines"), "Hello has no view timeline");
    fs::write(&links, source).expect("write the links");
    let out = Command::new("cargo")
        .current_dir(repo_root())
        .args(["check", "--offline", "--lib", "-p", "exact-core-link", "--target-dir"])
        .arg(&dir)
        .env("EXACT_CORE_LINKS", &links)
        .output()
        .expect("check the linker beside a plan");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
}
