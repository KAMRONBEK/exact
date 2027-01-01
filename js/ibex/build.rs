#[path = "../../plan/build/product.rs"]
mod product;

use std::{env, process::Command};

fn main() {
    let selection = product::selected("../../plan");
    println!("cargo:rustc-check-cfg=cfg(system_locale)");
    println!("cargo:rustc-check-cfg=cfg(system_display_names)");
    println!("cargo:rustc-check-cfg=cfg(exact_no_actor_modules)");
    let os = env::var("CARGO_CFG_TARGET_OS").unwrap();
    println!("cargo:rustc-check-cfg=cfg(exact_script_streams)");
    // Android selects module readers from the app's bytecode in hybrid/build.sh.
    if os != "android" {
        println!("cargo:rustc-cfg=exact_script_streams");
    }
    if !matches!(os.as_str(), "ios" | "macos" | "android" | "windows") {
        return;
    }
    let mut sources = vec!["Language.swift"];
    if selection.locale {
        println!("cargo:rustc-cfg=system_locale");
        sources.push("Locale.swift");
    }
    if selection.display_names {
        println!("cargo:rustc-cfg=system_display_names");
        sources.push("DisplayNames.swift");
    }
    if matches!(os.as_str(), "android" | "windows") || sources.len() == 1 {
        return;
    }
    let arch = match env::var("CARGO_CFG_TARGET_ARCH").unwrap().as_str() {
        "aarch64" => "arm64",
        "x86_64" => "x86_64",
        _ => return,
    };
    let (sdk, platform) = match os.as_str() {
        "macos" => ("macosx", "macosx13.0"),
        "ios" if env::var("TARGET").unwrap().ends_with("-sim") || arch == "x86_64" => {
            ("iphonesimulator", "ios16.0-simulator")
        }
        "ios" => ("iphoneos", "ios16.0"),
        _ => return,
    };
    let out = env::var("OUT_DIR").unwrap();
    for source in &sources {
        println!("cargo:rerun-if-changed={source}");
    }
    let status = Command::new("xcrun")
        .args([
            "--sdk",
            sdk,
            "swiftc",
            "-target",
            &format!("{arch}-apple-{platform}"),
            "-parse-as-library",
            "-Osize",
            "-emit-library",
            "-static",
            "-whole-module-optimization",
            "-o",
            &format!("{out}/libexact_locale.a"),
        ])
        .args(sources)
        .status()
        .expect("compile the Foundation locale binding");
    assert!(status.success());
    println!("cargo:rustc-link-search=native={out}");
    if sdk == "macosx" {
        println!("cargo:rustc-link-search=native=/usr/lib/swift");
    }
    println!("cargo:rustc-link-lib=static=exact_locale");
}
