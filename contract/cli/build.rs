//! Tell the library when Cargo builds it outside this checkout, as for most apps'
//! build scripts. It then holds the checkout's path, which the compiler declares
//! as an input, so a build cache keeps one library for each checkout. Inside, it
//! holds no path and every checkout can share it.
use std::path::Path;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rustc-check-cfg=cfg(outside_checkout)");
    // Cargo names a source from the root of the workspace it builds, and by its
    // absolute path when the package is outside that workspace.
    if Path::new(file!()) != Path::new("contract/cli/build.rs") {
        println!("cargo:rustc-cfg=outside_checkout");
    }
}
