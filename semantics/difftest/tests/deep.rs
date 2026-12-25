//! `difftest verify` compiles a contract of the supported depth. A debug build needs more stack for
//! that than Windows gives a main thread.

use std::process::Command;

#[test]
fn verify_takes_120_nested_columns() {
    let mut app = String::from("component App\n  view\n");
    for depth in 2..122 {
        app += &format!("{}column\n", "  ".repeat(depth));
    }
    app += &format!("{}text \"Deep\"\n", "  ".repeat(122));
    let file = std::env::temp_dir().join(format!("exact-deep-{}.contract", std::process::id()));
    std::fs::write(&file, app).unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_difftest"))
        .arg("verify")
        .arg(&file)
        .args(["--runner-only", "--walks", "1", "--steps", "1"])
        .output()
        .unwrap();
    std::fs::remove_file(&file).unwrap();
    let said = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{}: {said}", run.status);
}
