#[track_caller]
pub(super) fn run_at(dir: impl AsRef<std::path::Path>, script: &str) {
    let out = std::process::Command::new("node")
        .args(["--input-type=module", "-e", script])
        .current_dir(dir)
        .output()
        .expect("run the module with Node");
    assert!(out.status.success(), "Node failed: {out:?}");
}
