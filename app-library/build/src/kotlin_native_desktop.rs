//! Linux and Windows desktop C-shim compilation and shared-library linking helpers for
//! Kotlin/Native 2.5.0 (`linux_arm64`, `linux_x64`, `mingw_x64`) (LLP 1279 D6).

use crate::{c::find_unix_cc, env_value, kotlin_native::KotlinNativeTools, run, write_changed};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// Locates Kotlin/Native's bundled MinGW `gcc.exe` (or `clang.exe`) inside `KONAN_DATA_DIR`.
pub(crate) fn find_kn_mingw_gcc(tools: &KotlinNativeTools) -> Result<PathBuf, String> {
    let deps = tools.konan_data_dir.join("dependencies");
    if let Ok(entries) = fs::read_dir(&deps) {
        let mut dirs: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.is_dir()
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("msys2-mingw-w64-x86_64"))
            })
            .collect();
        dirs.sort();
        for dir in dirs.into_iter().rev() {
            for rel in [
                "bin/gcc.exe",
                "bin/x86_64-w64-mingw32-gcc.exe",
                "bin/clang.exe",
            ] {
                let p = dir.join(rel);
                if p.is_file() {
                    return Ok(p);
                }
            }
        }
    }
    Err(format!(
        "Kotlin/Native MinGW toolchain not found under {}; run konanc once to fetch msys2-mingw-w64-x86_64.",
        deps.display()
    ))
}

/// Locates a C compiler for compiling the Kotlin/Native C11 shim and linking on Linux/Windows.
pub(crate) fn desktop_kn_cc(
    target: &str,
    tools: &KotlinNativeTools,
    env_pairs: &[(&str, &str)],
) -> Result<Command, String> {
    if target.contains("windows") {
        let gcc = find_kn_mingw_gcc(tools)?;
        let mut cmd = Command::new(&gcc);
        if let Some(bin) = gcc.parent() {
            let cur_path = std::env::var_os("PATH").unwrap_or_default();
            let mut merged = std::ffi::OsString::from(bin);
            merged.push(";");
            merged.push(cur_path);
            cmd.env("PATH", merged);
        }
        return Ok(cmd);
    }
    let lower = target.replace('-', "_");
    if let Some(cc) = env_value(env_pairs, &format!("CC_{lower}")) {
        return Ok(Command::new(cc));
    }
    if let Some((bin, gcc)) = cross_linux_tools(target, tools)? {
        // The GCC distribution supplies headers and libraries. Its executables are Linux ELF.
        let mut cmd = Command::new(bin.join("clang"));
        cmd.arg(format!("--target={target}"))
            .arg(format!("--gcc-toolchain={}", gcc.display()))
            .arg(format!(
                "--sysroot={}",
                gcc.join(target).join("sysroot").display()
            ))
            .arg("-fuse-ld=lld");
        return Ok(cmd);
    }
    Ok(Command::new(find_unix_cc(target, env_pairs)))
}

fn cross_linux_tools(
    target: &str,
    tools: &KotlinNativeTools,
) -> Result<Option<(PathBuf, PathBuf)>, String> {
    if !target.contains("linux") || !cfg!(target_os = "macos") {
        return Ok(None);
    }
    let deps = tools.konan_data_dir.join("dependencies");
    let mut dirs: Vec<_> = fs::read_dir(&deps)
        .map_err(|e| format!("{}: {e}", deps.display()))?
        .flatten()
        .map(|entry| entry.path())
        .collect();
    dirs.sort();
    let llvm = dirs
        .iter()
        .rev()
        .find(|p| p.join("bin/clang").is_file() && p.join("bin/ld.lld").is_file());
    let gcc = dirs
        .iter()
        .rev()
        .find(|p| p.join(target).join("sysroot/usr/include").is_dir());
    match (llvm,gcc) {
        (Some(llvm), Some(gcc)) => Ok(Some((llvm.join("bin"), gcc.clone()))),
        _ => Err(format!("Missing Kotlin/Native LLVM or {target} sysroot in {}. Compile the Kotlin target with konanc first.", deps.display())),
    }
}

pub(crate) fn archive(
    target: &str,
    tools: &KotlinNativeTools,
    env: &[(&str, &str)],
    library: &Path,
    kn_archive: &Path,
    entry: &Path,
    objects: &[PathBuf],
) -> Result<(), String> {
    let key = format!("AR_{}", target.replace('-', "_"));
    let ar = if let Some(path) = env_value(env, &key) {
        PathBuf::from(path)
    } else if target.contains("windows") {
        find_kn_mingw_gcc(tools)?.with_file_name("ar.exe")
    } else if let Some((bin, _)) = cross_linux_tools(target, tools)? {
        bin.join("llvm-ar")
    } else {
        PathBuf::from("ar")
    };
    // Extracting and repacking loses members with the same name.
    fs::copy(kn_archive, library).map_err(|e| format!("{}: {e}", library.display()))?;
    let mut cmd = Command::new(ar);
    cmd.arg("rcs").arg(library).arg(entry).args(objects);
    run(cmd, "archive app.kt (Kotlin/Native)")
}

/// Links a standalone Kotlin/Native shared library (`Cdylib`) on Linux or Windows.
#[allow(clippy::too_many_arguments)]
pub(crate) fn link_desktop_kn_cdylib(
    target: &str,
    tools: &KotlinNativeTools,
    env_pairs: &[(&str, &str)],
    out_dir: &Path,
    release: bool,
    entry_o: &Path,
    archives: &[PathBuf],
    extra_objects: &[PathBuf],
    extra_link_flags: &[String],
    export_symbol: &str,
    out_lib: &Path,
) -> Result<(), String> {
    let mut link = desktop_kn_cc(target, tools, env_pairs)?;
    if target.contains("windows") {
        let def = out_dir.join(format!("{export_symbol}.def"));
        write_changed(&def, &format!("EXPORTS\n  {export_symbol}\n"))?;
        link.args([
            "-shared",
            if release { "-O2" } else { "-O1" },
            "-static-libgcc",
            "-static-libstdc++",
            "-Wl,--gc-sections",
        ])
        .args(release.then_some("-Wl,-s"))
        .arg(&def)
        .arg(entry_o)
        .args(archives)
        .args(extra_objects)
        .args(extra_link_flags)
        .args([
            "-Wl,-Bstatic",
            "-lstdc++",
            "-lwinpthread",
            "-Wl,-Bdynamic",
            "-lbcrypt",
            "-lws2_32",
            "-ladvapi32",
            "-luserenv",
            "-lpsapi",
            "-lole32",
            "-lkernel32",
            "-o",
        ])
        .arg(out_lib);
        run(link, "link app.kt (Kotlin/Native Windows DLL)")
    } else {
        let map = out_dir.join(format!("{export_symbol}.map"));
        write_changed(
            &map,
            &format!("{{\n  global: {export_symbol};\n  local: *;\n}};\n"),
        )?;
        link.args([
            "-shared",
            "-fPIC",
            if release { "-O2" } else { "-O1" },
            "-Wl,--gc-sections",
            &format!("-Wl,--version-script={}", map.display()),
            "-Wl,--exclude-libs,ALL",
        ])
        .args(release.then_some("-Wl,--strip-all"))
        .arg(entry_o)
        .args(archives)
        .args(extra_objects)
        .args(extra_link_flags)
        .args(["-lstdc++", "-lpthread", "-ldl", "-lm", "-o"])
        .arg(out_lib);
        run(link, "link app.kt (Kotlin/Native Linux SO)")
    }
}
