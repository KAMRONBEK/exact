//! C, Swift and Kotlin draw the bytes that `app-library/sdk/src/random.rs` draws from one seed.

use super::*;

const EXPECTED: &str = "c35f4de527d85fc6 ae02d170a18ff551 c048cfc4b2d6c92e";

fn output(mut command: std::process::Command) -> String {
    let out = command.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
}

/// C++, Zig, Laser S and Blood draw through this header too.
#[test]
fn c_draws_the_same_bytes_from_a_seed() {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.c");
    std::fs::write(
        &main,
        r#"#include "exact_app.h"
#include <stdio.h>
static void hex(const uint8_t *b, int n, const char *end) {
    for (int i = 0; i < n; i++) printf("%02x", b[i]);
    printf("%s", end);
}
int main(void) {
    exact_rng_ rng = { 0 };
    uint8_t first[70], second[8];
    exact_rng_reseed_(&rng, (const uint32_t[8]){ 1, 2, 3, 4, 5, 6, 7, 0xfffffff8u });
    exact_rng_fill_(&rng, first, sizeof(first));
    exact_rng_reseed_(&rng, (const uint32_t[8]){ 9, 9, 9, 9, 9, 9, 9, 9 });
    exact_rng_fill_(&rng, second, sizeof(second));
    hex(first, 8, " ");
    hex(first + 62, 8, " ");
    hex(second, 8, "");
}
"#,
    )
    .unwrap();
    let bin = dir.path().join("random");
    let mut clang = std::process::Command::new("clang");
    clang
        .arg("-I")
        .arg(root().join("app-library/abi/include"))
        .arg("-I")
        .arg(root().join("app-library/c"))
        .arg(&main)
        .arg("-o")
        .arg(&bin);
    output(clang);
    assert_eq!(output(std::process::Command::new(bin)), EXPECTED);
}

#[test]
#[cfg(target_os = "macos")]
fn swift_draws_the_same_bytes_from_a_seed() {
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("main.swift");
    std::fs::write(
        &main,
        r#"func hex(_ bytes: ArraySlice<UInt8>) -> String {
  bytes.map { ($0 < 16 ? "0" : "") + String($0, radix: 16) }.joined()
}
var random = ChaChaRandom()
random.reseed([1, 2, 3, 4, 5, 6, 7, 0xffff_fff8])
let first = random.bytes(70)
random.reseed([UInt32](repeating: 9, count: 8))
print(hex(first[..<8]), hex(first[62...]), hex(random.bytes(8)[...]))
"#,
    )
    .unwrap();
    let bin = dir.path().join("random");
    let mut swiftc = std::process::Command::new("xcrun");
    swiftc
        .arg("swiftc")
        .arg(&main)
        .arg(root().join("app-library/swift/Sources/ExactApp/Random.swift"))
        .arg("-o")
        .arg(&bin);
    output(swiftc);
    assert_eq!(output(std::process::Command::new(bin)), EXPECTED);
}

#[test]
fn kotlin_draws_the_same_bytes_from_a_seed() {
    if !test_compiler(Language::Kotlin) {
        return;
    }
    let tools = kotlin::find_kotlin_tools().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let main = dir.path().join("Main.kt");
    std::fs::write(
        &main,
        r#"package exact.app
fun hex(bytes: List<Byte>) = bytes.joinToString("") { "%02x".format(it) }
fun main() {
    val random = ChaChaRandom()
    random.reseed(longArrayOf(1, 2, 3, 4, 5, 6, 7, 0xfffffff8))
    val first = random.bytes(70).toList()
    random.reseed(LongArray(8) { 9 })
    println("${hex(first.take(8))} ${hex(first.drop(62))} ${hex(random.bytes(8).toList())}")
}
"#,
    )
    .unwrap();
    let jar = dir.path().join("random.jar");
    let mut kotlinc = std::process::Command::new(&tools.java);
    kotlinc
        .arg("-cp")
        .arg(&tools.compiler_jar)
        .args([
            "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
            "-no-stdlib",
            "-no-reflect",
            "-cp",
        ])
        .arg(&tools.stdlib_jar)
        .arg("-d")
        .arg(&jar)
        .arg(&main)
        .arg(root().join("app-library/kotlin/src/common/Random.kt"));
    output(kotlinc);
    let classes = std::env::join_paths([&jar, &tools.stdlib_jar]).unwrap();
    let mut java = std::process::Command::new(&tools.java);
    java.arg("-cp").arg(classes).arg("exact.app.MainKt");
    assert_eq!(output(java), EXPECTED);
}
