//! Builds an app's Rust provider and connects it to the module's Swift (LLP 1172.008.003 D3).
use super::local::Build;
#[cfg(target_os = "macos")]
use crate::build::world;
use crate::build::{core_product, paths::cargo_home, swift_args};
use crate::tool_command;
use exact_module_schema::{codegen, local, ModuleSchema};
use sha2::{Digest, Sha256};
use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    ffi::{OsStr, OsString},
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const SWIFT: &str = include_str!("../../../../native-views/ModuleWorker.swift");
const WORKER: &str = include_str!("../../../../native-views/module_worker.rs");

const HEADER: &str = "\
#include <stddef.h>
#include <stdint.h>
struct exact_module_worker;
struct exact_module_worker *exact_module_ModuleName_open(const uint8_t *folder, size_t length);
void exact_module_ModuleName_call(struct exact_module_worker *worker, uint64_t ticket, const uint8_t *operation, size_t operation_length, const uint8_t *fields, size_t fields_length, void *owner, void (*reply)(void *owner, uint32_t status, const uint8_t *bytes, size_t length));
void exact_module_ModuleName_cancel(struct exact_module_worker *worker, uint64_t ticket);
void exact_module_ModuleName_close(struct exact_module_worker *worker);
";

/// The root of the crate that Cargo builds. The provider keeps its own path in diagnostics.
const ENTRY: &str = r#"#[allow(dead_code)]
mod api;
#[path = "ModuleSource"]
mod implementation;
#[allow(dead_code)]
mod worker;

use std::{ffi::c_void, slice};
use worker::{Answer, Reply, Worker};

unsafe fn text(bytes: *const u8, length: usize) -> String {
    if bytes.is_null() {
        return String::new();
    }
    String::from_utf8_lossy(unsafe { slice::from_raw_parts(bytes, length) }).into_owned()
}

#[unsafe(export_name = "exact_module_ModuleName_open")]
unsafe extern "C" fn open(folder: *const u8, length: usize) -> Box<Worker> {
    Box::new(Worker::open::<api::Provider>(unsafe { text(folder, length) }.into()))
}

#[unsafe(export_name = "exact_module_ModuleName_call")]
unsafe extern "C" fn call(
    worker: &Worker,
    ticket: u64,
    operation: *const u8,
    operation_length: usize,
    fields: *const u8,
    fields_length: usize,
    owner: *mut c_void,
    reply: Answer,
) {
    unsafe {
        worker.call(
            ticket,
            text(operation, operation_length),
            text(fields, fields_length),
            Reply::new(owner, reply),
        )
    }
}

#[unsafe(export_name = "exact_module_ModuleName_cancel")]
extern "C" fn cancel(worker: &Worker, ticket: u64) {
    worker.cancel(ticket)
}

#[unsafe(export_name = "exact_module_ModuleName_close")]
extern "C" fn close(_: Box<Worker>) {}
"#;

pub(super) struct Library {
    /// The folder of `lib.rs`.
    directory: PathBuf,
    api: String,
    inputs: BTreeSet<PathBuf>,
}

/// What the app's link and the module's Swift need from a built library.
pub(super) struct Built {
    pub(super) link: Vec<String>,
    pub(super) interface: PathBuf,
}

impl Library {
    pub(super) fn new(
        schema: &ModuleSchema,
        directory: PathBuf,
        inputs: BTreeSet<PathBuf>,
    ) -> Result<Self, String> {
        Ok(Self {
            // Two apps can have the same relative path, and the cache key comes from it.
            directory: directory.canonicalize().map_err(|e| format!("{}: {e}", directory.display()))?,
            api: codegen::generate_ios_rust(schema).map_err(|error| {
                format!("{error}. To keep the declaration, replace rust/lib.rs with a Swift provider in ios/")
            })?,
            inputs,
        })
    }

    pub(super) fn source(&self) -> PathBuf {
        self.directory.join("lib.rs")
    }

    fn package(&self) -> Cow<'_, str> {
        let folder = self.directory.parent().and_then(Path::file_name);
        folder.unwrap_or_default().to_string_lossy()
    }

    fn interface_name(module: &str) -> String {
        format!("ExactRust_{module}")
    }

    pub(super) fn swift(&self, module: &str) -> String {
        let source = SWIFT
            .replace("moduleName", module)
            .replace("module-folder", &self.package());
        format!("internal import {}\n{source}", Self::interface_name(module))
    }

    pub(super) fn build(&self, module: &str, ctx: &Build<'_>) -> Result<Built, String> {
        let target = match ctx.sdk_name {
            "iphoneos" => "aarch64-apple-ios",
            "iphonesimulator" => "aarch64-apple-ios-sim",
            other => return Err(format!("no Rust target for the {other} SDK")),
        };
        let minimum = ctx
            .triple
            .trim_start_matches("arm64-apple-ios")
            .trim_end_matches("-simulator");
        let interface = ctx.out.join(format!("{module}Rust"));
        fs::create_dir_all(&interface).map_err(|e| e.to_string())?;
        keep(
            &interface.join("module.modulemap"),
            &format!(
                "module {} {{ header \"calls.h\" }}\n",
                Self::interface_name(module)
            ),
        )?;
        keep(
            &interface.join("calls.h"),
            &HEADER.replace("ModuleName", module),
        )?;
        // Another app that shares this cache can have a module of the same name.
        let app = self.directory.ancestors().nth(3).unwrap_or(&self.directory);
        let key = Sha256::digest(app.as_os_str().as_encoded_bytes()).into();
        let (cache, _lease) = exact_native_cache::workspace(&ctx.cache.join("rust"), key, 4)
            .map_err(|e| format!("{}: {e}", ctx.cache.display()))?;
        let (archive, libraries) = self.archive(module, &cache, target, minimum)?;
        let object = ctx.out.join(format!("{module}Rust.o"));
        isolate(&archive, target, minimum, module, &object)?;
        let mut link = vec![object.display().to_string()];
        // A library name such as -language-mode can also be a Swift driver option.
        link.extend(swift_args("-Xlinker", libraries.split_whitespace()));
        Ok(Built { link, interface })
    }

    /// Build in a folder that outlives this app's staging, so Cargo repeats only what changed.
    fn archive(
        &self,
        module: &str,
        cache: &Path,
        target: &str,
        minimum: &str,
    ) -> Result<(PathBuf, String), String> {
        let name = format!("exact_{}", self.package().replace('-', "_"));
        let stage = cache.join(module);
        fs::create_dir_all(&stage).map_err(|e| format!("{}: {e}", stage.display()))?;
        let stage = stage.canonicalize().map_err(|e| e.to_string())?;
        let source = self.source().canonicalize().map_err(|e| e.to_string())?;
        let quoted = format!("{:?}", source.display().to_string());
        keep(
            &stage.join("Cargo.toml"),
            &local::rust::staged_manifest(&self.directory, &name)?,
        )?;
        keep(
            &stage.join("entry.rs"),
            &ENTRY
                .replace("ModuleName", module)
                .replace("\"ModuleSource\"", &quoted),
        )?;
        keep(&stage.join("api.rs"), &self.api)?;
        keep(&stage.join("worker.rs"), WORKER)?;
        let variables: BTreeMap<_, _> = std::env::vars_os()
            .filter(|(name, _)| name.to_str().is_some_and(passes))
            .collect();
        // Work in the provider's folder, where its toolchain file and configuration are.
        let tool = |program: &str| {
            let mut tool = tool_command(program);
            tool.env_clear()
                .envs(&variables)
                .current_dir(&self.directory);
            tool
        };
        let rust = self.run(tool("rustc").args(["--print", "sysroot"]), target)?;
        let target_dir = stage.with_file_name("target");
        let folder = toml::Value::String(target_dir.display().to_string());
        let mut cargo = tool("cargo");
        cargo
            .args(["rustc", "--lib", "--release", "--target", target])
            .args(["--message-format=json-render-diagnostics", "--config"])
            .arg("profile.release.panic=\"unwind\"")
            .args(["--config", &format!("build.build-dir={folder}")])
            // Cargo shortens the paths in its record that lead into this folder, without the detours
            // on the way. No path leads into a file, so each one stays as the code has it.
            .args(["--config", "build.dep-info-basedir=\"/dev/null\""])
            .arg("--manifest-path")
            .arg(stage.join("Cargo.toml"))
            .arg("--target-dir")
            .arg(&target_dir)
            // Cargo then takes no flag, compiler or wrapper from a configuration file.
            .env(
                "CARGO_ENCODED_RUSTFLAGS",
                self.shorter_paths(&target_dir, rust.trim_end(), &variables)?,
            )
            .env("RUSTC", "rustc")
            .env("RUSTC_WRAPPER", "")
            .env("RUSTC_WORKSPACE_WRAPPER", "")
            .env("IPHONEOS_DEPLOYMENT_TARGET", minimum);
        if self.directory.join("Cargo.toml").exists() {
            let lock = fs::read_to_string(self.directory.join("Cargo.lock"));
            keep(&stage.join("Cargo.lock"), &lock.map_err(|e| e.to_string())?)?;
            cargo.arg("--locked");
        }
        let libraries = stage.join(format!("libraries-{target}.txt"));
        // Put the provider's own code in one member. The calls need it, so `isolate` takes it all.
        cargo.args(["--", "-Ccodegen-units=1"]).arg(format!(
            "--print=native-static-libs={}",
            libraries.display()
        ));
        let messages = self.run(&mut cargo, target)?;
        let archive = core_product::artifact_archive(&messages, &name)
            .ok_or("Cargo did not report the provider's library")?;
        self.check_inputs(&archive.with_extension("d"), &messages, &stage, &variables)?;
        let libraries =
            fs::read_to_string(&libraries).map_err(|e| format!("{}: {e}", libraries.display()))?;
        Ok((archive, libraries))
    }

    fn run(&self, command: &mut Command, target: &str) -> Result<String, String> {
        let folder = self.directory.display();
        let output = command.stderr(Stdio::inherit()).output();
        let output = output.map_err(|e| match e.kind() {
            ErrorKind::NotFound => format!(
                "{folder} needs Rust. Install it from https://rustup.rs and run rustup target add {target}"
            ),
            _ => format!("cannot run Rust: {e}"),
        })?;
        if !output.status.success() {
            return Err(format!(
                "{folder} did not build for {target} (Rust's output is above)"
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// The flags that keep the developer's folders out of the app, where `rust` is the folder of
    /// the toolchain. Rust writes the path of a source beside each check that can panic.
    fn shorter_paths(
        &self,
        target_dir: &Path,
        rust: &str,
        variables: &BTreeMap<OsString, OsString>,
    ) -> Result<String, String> {
        let sources = local::rust::home(&self.directory, &self.inputs)?;
        let cache = cargo_home(&self.directory, variables);
        let mut folders = vec![
            (Some(target_dir.to_owned()), "target"),
            (Some(rust.into()), "rust"),
            (
                cache.as_ref().and_then(|dir| dir.canonicalize().ok()),
                "cargo",
            ),
            (cache, "cargo"),
            (variables.get(OsStr::new("HOME")).map(PathBuf::from), "~"),
            (Some(sources), ""),
        ];
        // Rust uses the last match. Keep the source mapping last when the roots coincide.
        folders.sort_by(|a, b| a.0.cmp(&b.0));
        folders.dedup();
        let flags = folders.iter().filter_map(|(from, to)| {
            let from = from.as_ref()?.display();
            Some(format!("--remap-path-prefix={from}={to}"))
        });
        Ok(flags.collect::<Vec<_>>().join("\u{1f}"))
    }

    /// The app's release records what the provider builds from, so Cargo may read nothing else.
    fn check_inputs(
        &self,
        record: &Path,
        messages: &str,
        stage: &Path,
        variables: &BTreeMap<OsString, OsString>,
    ) -> Result<(), String> {
        let text = fs::read_to_string(record).map_err(|e| format!("{}: {e}", record.display()))?;
        let read: BTreeSet<_> = recorded(&text).collect();
        // What the build makes in its own folders is no input. A script can lead a path out of them
        // by `..` or a link, and back, so look at each step and take no link.
        let target = stage.with_file_name("target");
        let inside = |path: &Path| path.starts_with(stage) || path.starts_with(&target);
        let stays = |step: &Path| {
            !step.is_symlink()
                && (!step.ends_with("..") || step.canonicalize().is_ok_and(|place| inside(&place)))
        };
        let made = |path: &Path| {
            inside(path) && path.ancestors().take_while(|step| inside(step)).all(stays)
        };
        let others = read.iter().filter(|path| !made(path));
        let reported: BTreeSet<_> = others.flat_map(|path| path.canonicalize()).collect();
        let place = |path: &Path| path.canonicalize().unwrap_or_default();
        // The lock pins the crates in Cargo's own folders. Cargo reports what the others read, but
        // not for a vendored crate or a local one that only downloads use.
        let cargo = cargo_home(&self.directory, variables).unwrap_or_default();
        let downloads = ["registry/src", "git/checkouts"].map(|folder| cargo.join(folder));
        // Cargo builds the app's code in this folder. What it builds elsewhere runs in the build and
        // can read any file of its crate.
        let app = record.ancestors().nth(2).unwrap_or(record);
        for row in core_product::artifacts(messages, "") {
            let path = |at| Path::new(row.pointer(at).and_then(|v| v.as_str()).unwrap_or_default());
            let source = path("/target/src_path");
            let pinned = downloads.iter().any(|folder| {
                source.starts_with(folder)
                    || folder
                        .canonicalize()
                        .is_ok_and(|folder| place(source).starts_with(folder))
            });
            if pinned || source.starts_with(stage) {
                continue;
            }
            let runs = !path("/filenames/0").starts_with(app);
            let folder = path("/manifest_path").parent().map(place);
            let whole = folder.is_some_and(|folder| self.inputs.contains(&folder));
            if !reported.contains(&place(source)) || (runs && !whole) {
                return Err(format!(
                    "{}: the release cannot cover {}, because Cargo does not report what it reads. Take the crate from its registry, or name it by path in the dependencies of Cargo.toml, not in a Cargo configuration",
                    self.directory.display(),
                    source.display()
                ));
            }
        }
        // `folder/../file` fails without that folder, so the release has to cover something there.
        // It does not cover the name of the folder that holds the app and its crates, or of one
        // above it.
        let home = local::rust::home(&self.directory, &self.inputs)?;
        let returns = |above: &Path| {
            let folder = above.parent().and_then(|path| path.canonicalize().ok());
            folder.is_some_and(|folder| {
                folder != home
                    && folder.starts_with(&home)
                    && self.inputs.iter().any(|input| input.starts_with(&folder))
            })
        };
        // A script can also name a missing file, so the release has to cover the folder where that
        // one would appear. A link could lead elsewhere later.
        let nearest = |path: &Path| path.ancestors().find_map(|p| p.canonicalize().ok());
        let covered = |path: &Path| {
            nearest(path).is_some_and(|place| self.inputs.contains(&place))
                && path.ancestors().filter(|p| p.ends_with("..")).all(returns)
                && !path.ancestors().any(Path::is_symlink)
                && !local::rust::left_out(path)
        };
        for path in &read {
            let named = local::rust::named(path, inside)?;
            if let Some(file) = named.iter().find(|file| !made(file) && !covered(file)) {
                return Err(format!(
                    "{} reads {}, which the release does not cover. Keep the file itself, not a link, in the crate that reads it, use a direct path to it, and name each local crate in Cargo.toml",
                    self.directory.display(),
                    file.display()
                ));
            }
        }
        Ok(())
    }
}

/// Whether Cargo gets the developer's variable `name`: one that finds its programs, its caches or
/// the network, or that styles its output. The release covers files alone, so the provider and
/// its crates see no other.
fn passes(name: &str) -> bool {
    let names = [
        "CARGO_BUILD_JOBS",
        "CARGO_HOME",
        "DEVELOPER_DIR",
        "GIT_ASKPASS",
        "HOME",
        "NO_COLOR",
        "PATH",
        "SSH_AUTH_SOCK",
        "TERM",
        "TMPDIR",
    ];
    let groups = [
        "CARGO_HTTP_",
        "CARGO_NET_",
        "CARGO_REGISTR",
        "CARGO_TERM_",
        "GIT_CONFIG",
        "GIT_SSH",
        "RUSTUP_",
        "SSL_CERT_",
    ];
    // This one would replace the toolchain file, which the release covers.
    name != "RUSTUP_TOOLCHAIN"
        && (names.contains(&name)
            || groups.iter().any(|group| name.starts_with(group))
            || matches!(
                name.to_ascii_lowercase().as_str(),
                "http_proxy" | "https_proxy" | "all_proxy" | "no_proxy"
            ))
}

/// The paths after the first colon of Cargo's record, which escapes a space.
fn recorded(text: &str) -> impl Iterator<Item = PathBuf> + '_ {
    text.lines()
        .filter_map(|line| line.split_once(": "))
        .flat_map(|(_, paths)| {
            let mut found = vec![String::new()];
            let mut chars = paths.chars().peekable();
            while let Some(c) = chars.next() {
                match c {
                    '\\' if chars.peek() == Some(&' ') => {
                        chars.next();
                        found.last_mut().unwrap().push(' ');
                    }
                    ' ' => found.push(String::new()),
                    c => found.last_mut().unwrap().push(c),
                }
            }
            found
        })
        .map(PathBuf::from)
}

/// Cargo compares times, so leave a file alone while its text is the same.
fn keep(path: &Path, text: &str) -> Result<(), String> {
    if fs::read(path).is_ok_and(|old| old == text.as_bytes()) {
        return Ok(());
    }
    fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The app and each library have their own Rust standard library. Take the members that the four
/// calls need or that Rust marks, and hide every other name.
#[cfg(target_os = "macos")]
fn isolate(
    archive: &Path,
    target: &str,
    minimum: &str,
    module: &str,
    object: &Path,
) -> Result<(), String> {
    let calls = ["call", "cancel", "close", "open"].map(|n| format!("_exact_module_{module}_{n}"));
    // The linker would otherwise add the absolute archive path to its debug map.
    let mut select = vec!["-S", "-exported_symbol", UNWINDER];
    for call in &calls {
        select.extend(["-u", call, "-exported_symbol", call]);
    }
    // A program keeps these although no code names them, such as a function that runs as it opens.
    // With `-force_load` instead, the app could not drop the unused code of the standard library.
    let names = world::xcrun(&["nm", "-gUm", "--no-llvm-bc"], &[archive]);
    let names = names.map_err(|e| e.to_string())?;
    for line in names.lines().filter(|n| n.contains("[no dead strip]")) {
        select.extend(["-u", line.rsplit(' ').next().unwrap_or_default()]);
    }
    world::prelink(archive, target, Some(minimum), &select, object).map_err(|e| e.to_string())?;
    let mut bytes = fs::read(object).map_err(|e| format!("{}: {e}", object.display()))?;
    yield_unwinder(&mut bytes).ok_or_else(|| format!("{}: no {UNWINDER}", object.display()))?;
    fs::write(object, bytes).map_err(|e| format!("{}: {e}", object.display()))
}

#[cfg(target_os = "macos")]
const UNWINDER: &str = "_rust_eh_personality";

/// Apple's linker accepts three unwinders in one app, and C++ and Objective-C may need two. Make
/// this definition weak so the app and all its providers share one Rust unwinder.
#[cfg(target_os = "macos")]
fn yield_unwinder(object: &mut [u8]) -> Option<()> {
    const SYMBOLS: usize = 2;
    let word = |object: &[u8], at: usize| {
        let bytes = object.get(at..at + 4)?.try_into().ok()?;
        Some(u32::from_le_bytes(bytes) as usize)
    };
    let unwinder = format!("{UNWINDER}\0");
    let mut command = 32;
    for _ in 0..word(object, 16)? {
        if word(object, command)? != SYMBOLS {
            command += word(object, command + 4)?;
            continue;
        }
        let [symbols, count, names] = [8, 12, 16].map(|field| word(object, command + field));
        let (symbols, names) = (symbols?, names?);
        for symbol in (0..count?).map(|index| symbols + index * 16) {
            let name = names + word(object, symbol)?;
            let debugging = object.get(symbol + 4)? & 0xe0 != 0;
            if !debugging && object.get(name..)?.starts_with(unwinder.as_bytes()) {
                object[symbol + 6] |= 0x80;
                return Some(());
            }
        }
    }
    None
}

#[cfg(not(target_os = "macos"))]
fn isolate(_: &Path, _: &str, _: &str, module: &str, _: &Path) -> Result<(), String> {
    Err(format!(
        "{module} is written in Rust. Build it for iOS on a Mac"
    ))
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
