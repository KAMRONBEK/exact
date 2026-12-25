// Every program needs the same Windows compatibility settings, the test executables and an
// app's own program too. Windows lets a child window be a layer only with them, and they
// affect even the word boundaries that a system control reports.
pub fn main() {
    println!("cargo:rerun-if-changed=Cargo.toml");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        let folder = std::env::var("OUT_DIR").expect("OUT_DIR");
        let path = std::path::Path::new(&folder).join("Exact.manifest");
        std::fs::write(&path, include_str!("Exact.manifest")).expect("application manifest");
        println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", path.display());
    }
}
