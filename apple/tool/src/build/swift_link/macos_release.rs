//! The release build of the macOS host object: its Swift flags, its linker flags and the
//! symbols that stay exported.
use super::*;

/// Compile the macOS host object and retain its DWARF for dsymutil.
pub fn compile_macos_release(
    packages: &native_views::local::Packages,
    has_launch_parts: bool,
    unsigned: bool,
    work: &Path,
    mut args: Vec<String>,
    package_links: &[String],
) -> Result<Vec<String>> {
    let app_swift = has_app_swift(packages, has_launch_parts);
    let obj_dir = work.join("obj");
    if obj_dir.exists() {
        fs::remove_dir_all(&obj_dir)?;
    }
    fs::create_dir_all(&obj_dir)?;
    let object = obj_dir.join("host_swift.o");
    // The separate object build must resolve each provider's imported SDKs.
    for pair in package_links.windows(2) {
        if matches!(pair[0].as_str(), "-I" | "-F" | "-Xcc") {
            args.extend_from_slice(pair);
        }
    }
    args.extend(macos_release_swift_flags(app_swift));
    args.extend(["-o".into(), object.display().to_string()]);
    run_swift(&args, work)?;

    let mut inputs = packages.provider_archives(work);
    if app_swift {
        inputs.push(object.clone());
    }
    let mut link = macos_release_link_flags(unsigned, &inputs)?;
    link.push(object.display().to_string());
    Ok(link)
}

pub(super) fn has_app_swift(packages: &native_views::local::Packages, launch: bool) -> bool {
    launch || !packages.legacy.is_empty()
}

pub(super) fn macos_release_swift_flags(app_swift: bool) -> Vec<String> {
    let mut compile: Vec<_> =
        swift_args("-Xfrontend", ["-internalize-at-link", "-mergeable-traps"]).collect();
    // `-conditional-runtime-records` must stay out: it leaves a private class with an
    // Objective-C superclass out of the class list, and the runtime then aborts the app when
    // UIKit or AppKit looks the class up.
    // App code can inspect stored fields with Mirror.
    if !app_swift {
        compile.extend(swift_args("-Xfrontend", ["-disable-reflection-metadata"]));
    }
    compile
}

pub(super) fn macos_release_link_flags(unsigned: bool, inputs: &[PathBuf]) -> Result<Vec<String>> {
    let mut link = release_link_flags(unsigned, Some(inputs))?.0;
    link.extend(strings(&["-Xlinker", "-dead_strip_dylibs"]));
    Ok(link)
}

pub(super) fn release_link_flags(
    unsigned: bool,
    export_inputs: Option<&[PathBuf]>,
) -> Result<(Vec<String>, Vec<String>)> {
    let mut link = strings(&["-no-stdlib-rpath"]);
    link.extend(strings(&["-Xlinker", "-no_function_starts"]));
    // An unsigned arm64 build still needs the linker's ad hoc signature to launch.
    if !unsigned {
        link.extend(strings(&["-Xlinker", "-no_adhoc_codesign"]));
    }

    let mut exported = Vec::new();
    if let Some(inputs) = export_inputs {
        exported.extend(macos_swift_exports(inputs)?);
        if exported.is_empty() {
            link.extend(strings(&["-Xlinker", "-no_exported_symbols"]));
        } else {
            for symbol in exported.iter().map(String::as_str).chain(["_main"]) {
                link.extend(swift_args("-Xlinker", ["-exported_symbol", symbol]));
            }
        }
    }
    Ok((link, exported))
}

// Let Swift resolve conditional compilation and visibility. Only public C
// functions can be app hooks. The two AppKit callbacks belong to the host.
fn macos_swift_exports(inputs: &[PathBuf]) -> Result<std::collections::BTreeSet<String>> {
    return_if!(inputs.is_empty() => Ok(Default::default()));
    let mut args = strings(&["-gUm"]);
    args.extend(inputs.iter().map(|p| p.display().to_string()));
    let symbols = run("/usr/bin/nm", &args)?;
    Ok(symbols
        .lines()
        .filter_map(|line| {
            let (_, definition) = line.split_once("(__TEXT,__text) external ")?;
            // nm can print attributes such as [no dead strip] before the name.
            let symbol = definition.split_whitespace().next_back()?;
            let name = symbol.strip_prefix('_')?;
            return_if!(matches!(
                name,
                "main" | "exact_mac_bundled_plan" | "exact_mac_probe_failure"
            ) => None);
            let valid = name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                && name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_');
            valid.then(|| symbol.to_owned())
        })
        .collect())
}
