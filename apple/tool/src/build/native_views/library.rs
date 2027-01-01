//! Builds an app's Rust provider and connects it to the module's Swift (LLP 1172.008.003 D3).
use super::local::Build;
use crate::build::swift_args;
#[cfg(target_os = "macos")]
use crate::build::world;
use exact_module_schema::{
    codegen,
    local::rust::build::{self, keep, Provider},
    ModuleSchema, StreamContract, Target,
};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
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

const STREAM_HEADER: &str = "\
#include <stdbool.h>
struct exact_reader;
struct exact_reader *exact_module_ModuleName_start(struct exact_module_worker *, uint64_t, const uint8_t *, size_t, const uint8_t *, size_t, uint32_t, bool);
void exact_module_ModuleName_next(struct exact_reader *, void *, void (*)(void *, uint32_t, const uint8_t *, size_t));
void exact_module_ModuleName_stop(struct exact_reader *);
void exact_module_ModuleName_free(struct exact_reader *);
";

const STREAM_ENTRY: &str = r#"
use module::Json;
use worker::Reader;
#[allow(dead_code)]
mod stream;

#[unsafe(export_name = "exact_module_ModuleName_start")]
unsafe extern "C" fn start(
    worker: &Worker, ticket: u64, operation: *const u8, length: usize,
    fields: *const u8, size: usize, capacity: u32, lossless: bool,
) -> Box<Reader> {
    unsafe { Reader::start(worker, ticket, text(operation, length), text(fields, size), capacity, lossless) }
}

#[unsafe(export_name = "exact_module_ModuleName_next")]
unsafe extern "C" fn next(reader: &Reader, owner: *mut c_void, answer: Answer) {
    reader.next(unsafe { Reply::new(owner, answer) })
}

#[unsafe(export_name = "exact_module_ModuleName_stop")]
extern "C" fn stop(reader: &Reader) {
    reader.stop()
}

#[unsafe(export_name = "exact_module_ModuleName_free")]
extern "C" fn free(_: Box<Reader>) {}
"#;

/// The root of the crate that Cargo builds. The provider keeps its own path in diagnostics.
const ENTRY: &str = r#"#[allow(dead_code)]
mod api;
#[path = "ModuleSource"]
mod implementation;
mod json;
#[allow(dead_code)]
mod module;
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

#[derive(Debug)]
pub(super) struct Library {
    provider: Provider,
    api: String,
    streams: Vec<(String, StreamContract)>,
}

/// What the app's link and the module's Swift need from a built library.
pub(super) struct Built {
    pub(super) link: Vec<String>,
    pub(super) interface: PathBuf,
}

impl Library {
    pub(super) fn has_streams(&self) -> bool {
        !self.streams.is_empty()
    }

    pub(super) fn new(
        schema: &ModuleSchema,
        host: Target,
        directory: PathBuf,
        inputs: BTreeSet<PathBuf>,
        programs: &[&str],
    ) -> Result<Self, String> {
        Ok(Self {
            streams: schema
                .streams
                .iter()
                .map(|s| (s.name.clone(), s.contract))
                .collect(),
            provider: Provider::new(directory, inputs)?,
            api: codegen::generate_rust_provider_with_programs(schema, host, programs).map_err(
                |error| {
                    let folder = host.as_str();
                    format!("{error}. To keep the declaration, add a Swift provider in {folder}/")
                },
            )?,
        })
    }

    fn header(&self, module: &str) -> String {
        let mut header = HEADER.to_owned();
        if self.has_streams() {
            header.push_str(STREAM_HEADER);
        }
        header.replace("ModuleName", module)
    }

    fn interface_name(module: &str) -> String {
        format!("ExactRust_{module}")
    }

    pub(super) fn swift(&self, module: &str) -> String {
        let mut source = SWIFT
            .replace("moduleName", module)
            .replace("module-folder", &self.provider.package());
        if self.has_streams() {
            source = source.replace("(Data) -> Bool", "(Data) async -> Bool");
            let mut cases = String::from("switch name {\n");
            let mut latest = false;
            for (name, contract) in &self.streams {
                let (capacity, lossless) = contract.limit();
                let frame = matches!(contract, StreamContract::LatestValue { .. });
                latest |= frame;
                cases.push_str(&format!("  case {name:?}: return try await provider.observe(name, context.requestId, bytes, {capacity}, {lossless}, publish, {frame})\n"));
            }
            cases.push_str("  default: break\n  }");
            source = source
                .replace(
                    "// Stream storage",
                    "private var streams = [UInt64: RustStream]()",
                )
                .replace(
                    "// Close streams",
                    "for stream in streams.values { stream.stop() }\n    streams.removeAll()",
                )
                .replace("// Open stream", &cases);
            source.push_str(
                &include_str!("../../../../native-views/ModuleStream.swift")
                    .replace("moduleName", module),
            );
            if latest {
                source = source.replace(
                    "// latest samples",
                    r#"if latest {
          let input = AsyncThrowingStream<Data, any Error>(unfolding: { try await stream.next() })
          return try await ExactLatestSamples<Data>(context).observe(input, publish) { $0 }
        }"#,
                );
                source.push_str(include_str!("../../../../native-views/Samples.swift"));
                source.push_str(include_str!("../../../../native-views/LatestSamples.swift"));
            }
        }
        format!("internal import {}\n{source}", Self::interface_name(module))
    }

    pub(super) fn build(&self, module: &str, ctx: &Build<'_>) -> Result<Built, String> {
        let target = match ctx.sdk_name {
            "iphoneos" => "aarch64-apple-ios",
            "iphonesimulator" => "aarch64-apple-ios-sim",
            "macosx" => "aarch64-apple-darwin",
            other => return Err(format!("no Rust target for the {other} SDK")),
        };
        let minimum = ctx
            .triple
            .trim_start_matches("arm64-apple-ios")
            .trim_start_matches("arm64-apple-macos")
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
        keep(&interface.join("calls.h"), &self.header(module))?;
        // Another app that shares this cache can have a module of the same name.
        let app = self.provider.app().as_os_str();
        let key = Sha256::digest(app.as_encoded_bytes()).into();
        let (cache, _lease) = exact_native_cache::workspace(&ctx.cache.join("rust"), key, 4)
            .map_err(|e| format!("{}: {e}", ctx.cache.display()))?;
        let (archive, libraries) = self.archive(module, &cache, target, minimum)?;
        let object = ctx.out.join(format!("{module}Rust.o"));
        isolate(
            &archive,
            target,
            minimum,
            &self.calls(module),
            true,
            false,
            &object,
        )?;
        let mut link = vec![object.display().to_string()];
        // A library name such as -language-mode can also be a Swift driver option.
        link.extend(swift_args("-Xlinker", libraries.split_whitespace()));
        Ok(Built { link, interface })
    }

    fn archive(
        &self,
        module: &str,
        cache: &Path,
        target: &str,
        minimum: &str,
    ) -> Result<(PathBuf, String), String> {
        // The compiler runs in the provider's folder, so it needs the whole path.
        let stage = cache.canonicalize().map_err(|e| e.to_string())?;
        let stage = stage.join(module);
        let libraries = stage.join(format!("libraries-{target}.txt"));
        crate::raise_open_file_limit();
        let oldest = if target.ends_with("-darwin") {
            "MACOSX_DEPLOYMENT_TARGET"
        } else {
            "IPHONEOS_DEPLOYMENT_TARGET"
        };
        let mut entry = ENTRY.to_owned();
        let mut sources = vec![
            ("api.rs", self.api.as_str()),
            ("json.rs", build::JSON),
            ("later.rs", build::LATER),
            ("module.rs", build::MODULE),
            ("worker.rs", WORKER),
        ];
        let mut arguments = vec![
            "-Ccodegen-units=1".into(),
            format!("--print=native-static-libs={}", libraries.display()),
        ];
        if self.has_streams() {
            entry.push_str(STREAM_ENTRY);
            sources.extend([
                ("stream.rs", build::STREAM),
                (
                    "reader.rs",
                    include_str!("../../../../native-views/reader.rs"),
                ),
            ]);
            arguments.extend(["--cfg", "exact_streams"].map(String::from));
        }
        let archive = self.provider.build(&build::Library {
            stage: &stage,
            target,
            kind: "staticlib",
            entry: &entry.replace("ModuleName", module),
            sources: &sources,
            variables: &[(oldest, minimum.as_ref())],
            arguments: &arguments,
        })?;
        let libraries =
            fs::read_to_string(&libraries).map_err(|e| format!("{}: {e}", libraries.display()))?;
        Ok((archive, libraries))
    }

    /// The symbols that the app calls.
    fn calls(&self, module: &str) -> Vec<String> {
        let streams: &[_] = match self.has_streams() {
            true => &["start", "next", "stop", "free"],
            false => &[],
        };
        let calls = ["call", "cancel", "close", "open"].iter().chain(streams);
        calls
            .map(|name| format!("_exact_module_{module}_{name}"))
            .collect()
    }
}

/// The app and each library have their own runtime. Take the members that the exported calls need
/// or that the compiler marks, and hide every other name.
#[cfg(target_os = "macos")]
pub(in crate::build) fn isolate(
    archive: &Path,
    target: &str,
    minimum: &str,
    calls: &[String],
    rust_unwinder: bool,
    keep_debug: bool,
    object: &Path,
) -> Result<(), String> {
    // Strip debug map entries unless dsymutil will extract line tables before the final binary is
    // stripped (`keep_debug`), avoiding leaking absolute archive paths when no dSYM is produced.
    let mut select: Vec<&str> = if keep_debug { Vec::new() } else { vec!["-S"] };
    if rust_unwinder {
        select.extend(["-exported_symbol", UNWINDER]);
    }
    for call in calls {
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
    if rust_unwinder {
        let bytes = fs::read(object).map_err(|e| format!("{}: {e}", object.display()))?;
        yield_unwinder(object, bytes)?;
    }
    Ok(())
}

#[cfg(target_os = "macos")]
pub(in crate::build) const UNWINDER: &str = "_rust_eh_personality";

/// Apple's linker accepts three unwinders in one app, and C++ and Objective-C may need two. Make
/// this definition weak so the app, its providers and its world share one Rust unwinder.
#[cfg(target_os = "macos")]
pub(in crate::build) fn yield_unwinder(object: &Path, mut bytes: Vec<u8>) -> Result<(), String> {
    weaken_unwinder(&mut bytes).ok_or_else(|| format!("{}: no {UNWINDER}", object.display()))?;
    fs::write(object, bytes).map_err(|e| format!("{}: {e}", object.display()))
}

#[cfg(target_os = "macos")]
fn weaken_unwinder(object: &mut [u8]) -> Option<()> {
    const SYMBOLS: usize = 2;
    const EXPORTED_SECTION: u8 = 0x0e | 0x01; // N_SECT | N_EXT
    const WEAK_DEF: u8 = 0x80;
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
            let kind = *object.get(symbol + 4)?;
            if kind == EXPORTED_SECTION && object.get(name..)?.starts_with(unwinder.as_bytes()) {
                let entry = object.get_mut(symbol..symbol + 16)?;
                entry[6] |= WEAK_DEF;
                return Some(());
            }
        }
        return None;
    }
    None
}

#[cfg(not(target_os = "macos"))]
pub(in crate::build) fn isolate(
    archive: &Path,
    _: &str,
    _: &str,
    _: &[String],
    _: bool,
    _: bool,
    _: &Path,
) -> Result<(), String> {
    Err(format!(
        "{} needs Apple's linker. Build the app on a Mac",
        archive.display()
    ))
}

#[cfg(test)]
#[path = "library_tests.rs"]
mod tests;
