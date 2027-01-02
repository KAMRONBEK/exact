//! Compiled app code (`app.rs`, `app.c`, `app.swift`) beside `app.contract`, as one library
//! (LLP 1279 D1, D2). A development build opens it as the app starts, so an edit compiles no host.
//! A release links it.
use super::*;
pub use exact_library_build::{
    active_stream, capabilities, check_all_sources_for, check_service_grants, delivery_digest,
    detect_all, detect_all_for, direct, drawing_only_module, file, sends, services_for_plan,
    services_need, sources, Host, KotlinNativeDevCompiler, Language,
};
use exact_library_build::{
    apple_target, apple_triple, grants, lock_work, run, write_entry, xcrun_sdk_path, Built,
    CrateType, Package, WorkLock,
};
use std::{process::Command, result::Result};

/// The installed library answers the same calls in the staged script check and the build record.
pub(super) fn compiled_sources(linked: bool, app_dir: &Path) -> Result<Vec<String>, String> {
    if linked {
        sources(app_dir)
    } else {
        Ok(Vec::new())
    }
}

pub fn delivery_sources(linked: bool, app_dir: &Path) -> Result<String, String> {
    let native = compiled_sources(linked, app_dir)?.join(" ");
    Ok(format!("private let deliveryNativeSources = {native:?}\n"))
}

/// Its place in a development app for the Mac.
pub const BUNDLED: &str = "Contents/Frameworks/AppCode.dylib";
/// Its place in a development app for the iOS Simulator.
pub const IOS_BUNDLED: &str = "Frameworks/AppCode.dylib";

pub fn standalone(file: &str) -> String {
    format!(
        "An app with {file} needs a standalone build. Run `exact build macos` without a host pack."
    )
}

pub fn ios_standalone(file: &str) -> String {
    format!(
        "An app with {file} needs a standalone iOS build. Build from source without a host pack (or supply `--store-input` for `--profile app-store`). {} Add `--release` for a release.",
        exact_apple_stamp::classify::STANDALONE_BUILD
    )
}

pub fn uses_any(app: &Path, plan: &exact_plan::Plan) -> bool {
    let Ok(own) = sources(app) else {
        return false;
    };
    if exact_core_plan::app_source_names(plan).any(|name| own.iter().any(|source| source == name)) {
        return true;
    }
    exact_core_plan::has_app_sources(plan) && exact_library_build::uses_direct(app)
}

pub fn has_compiled_press(app: &Path, manifest: &contract::Manifest) -> bool {
    let Ok(activities) = manifest.live_activities() else {
        return false;
    };
    if !activities.iter().any(|a| a.press.is_some()) {
        return false;
    }
    let Ok(exported) = sources(app) else {
        return false;
    };
    activities.iter().any(|a| {
        a.press
            .as_deref()
            .is_some_and(|p| exported.iter().any(|name| name == p))
    })
}

pub fn c_headers(app: &Path, target: &str, minimum: &str) -> Vec<PathBuf> {
    let Ok(apple) = apple_target(target) else {
        return Vec::new();
    };
    let root = root();
    let env = [(apple.min_env, minimum)];
    let mut out = exact_library_build::c_headers(app, &root, target, &env);
    out.extend(exact_library_build::cpp_headers(app, &root, target, &env));
    out
}

pub fn c_headers_ios(app: &Path) -> Vec<PathBuf> {
    let min = contract::Manifest::read(app)
        .ok()
        .and_then(|m| {
            m.json
                .pointer("/host/ios/minimumOS")
                .and_then(|v| v.as_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "16.0".to_owned());
    c_headers(app, catalogue::target(true), &min)
}

pub fn file_name_in(app: &Path) -> &'static str {
    detect_all(app)
        .ok()
        .and_then(|v| v.into_iter().next())
        .map_or("app.rs", |(lang, _)| lang.file_name())
}

pub const HEADER: &str = "bool exact_app_libraries_install(void *, const void *);\nconst void *exact_app_libraries(void);\n";

pub const ACCOUNT_HEADER: &str =
    "bool exact_account_origin_install_app_libraries(void *, const void *);\nconst void *exact_app_libraries(void);\n";

pub const ACCOUNT_STREAM_HEADER: &str =
    "bool exact_account_view_has_pending_latest(void *);\nbool exact_account_view_calls_pump_frame(void *);\n";

pub const ACCOUNT_HTTP_HEADER: &str =
    "bool exact_account_origin_install_library_http(void *, void *(*)(void *, void (*)(void *, uint64_t, bool, uint16_t, const uint8_t *, size_t, const uint8_t *, size_t), void (*)(void *)), void (*)(void *, uint64_t, const uint8_t *, size_t, const uint8_t *, size_t, uint8_t, uint64_t), void (*)(void *, uint64_t), void (*)(void *));\n";

/// Emits the C declarations and concrete `installAccountAppCode` Swift overload for an Apple
/// account-origin app that uses compiled app code.
pub fn account_links(development: bool, http: bool, header: &mut String, swift: &mut String) {
    header.push_str(ACCOUNT_HEADER);
    if http {
        header.push_str(http_links::LIBRARY_HTTP_HEADER);
        header.push_str(ACCOUNT_HTTP_HEADER);
    }
    swift.push_str(&account_swift(development, http));
}

pub fn account_swift(development: bool, http: bool) -> String {
    let http_install = if http {
        "  _ = exact_account_origin_install_library_http(\n    origin, openLibraryHTTP, startLibraryHTTP, cancelLibraryHTTP, closeLibraryHTTP)\n"
    } else {
        ""
    };
    if development {
        format!(
            r#"private let accountAppCode = Bundle.main.privateFrameworksPath.map {{ $0 + "/AppCode.dylib" }}
func installAccountAppCode(_ origin: UnsafeMutableRawPointer) {{
{http_install}  guard let accountAppCode, FileManager.default.fileExists(atPath: accountAppCode) else {{ return }}
  typealias Entry = @convention(c) () -> UnsafeRawPointer?
  guard let library = dlopen(accountAppCode, RTLD_NOW), let entry = dlsym(library, "exact_app_libraries")
  else {{
    fputs("exact: \(dlerror().map {{ String(cString: $0) }} ?? "AppCode.dylib has no entry")\n", stderr)
    return
  }}
  _ = exact_account_origin_install_app_libraries(origin, unsafeBitCast(entry, to: Entry.self)())
}}
"#
        )
    } else {
        format!(
            r#"func installAccountAppCode(_ origin: UnsafeMutableRawPointer) {{
{http_install}  _ = exact_account_origin_install_app_libraries(origin, exact_app_libraries())
}}
"#
        )
    }
}

pub const WIDGET_LIBRARY_HEADER: &str =
    "const void *exact_app_libraries(void);\n\
bool exact_widget_library_refresh(const uint8_t *, size_t, const void *, double, void *, void (*)(void *, const uint8_t *, size_t));\n";

pub const WIDGET_LIBRARY_HTTP_HEADER: &str =
    "bool exact_widget_library_refresh_http(const uint8_t *, size_t, const void *, double, \
void *(*)(void *, void (*)(void *, uint64_t, uint8_t, uint16_t, const uint8_t *, size_t, uint64_t), void (*)(void *)), \
void (*)(void *, uint64_t, const uint8_t *, size_t, uint8_t, const uint8_t *, size_t, uint64_t, int64_t, uint8_t, const uint8_t *, size_t, uint8_t, uint64_t), \
void (*)(void *, uint64_t), \
void (*)(void *, uint64_t, const uint8_t *, size_t, bool), \
void (*)(void *, uint64_t), \
void (*)(void *), \
void *, void (*)(void *, const uint8_t *, size_t));\n";

/// A statically linked build calls the entry that is linked into it.
pub const LINKED: &str = r#"let hasAppCode = true
func loadAppCodeLibraries() -> UnsafeRawPointer? { exact_app_libraries() }
func installAppCode(_ worker: UnsafeMutableRawPointer) -> Bool {
  exact_app_libraries_install(worker, loadAppCodeLibraries())
}
"#;

/// The one place that loads code into a process, and only as a development app starts. An app
/// without compiled app code has no such file.
pub const LOADED: &str = r#"private let appCode = Bundle.main.privateFrameworksPath.map { $0 + "/AppCode.dylib" }
let hasAppCode = appCode.map(FileManager.default.fileExists(atPath:)) ?? false
func loadAppCodeLibraries() -> UnsafeRawPointer? {
  guard hasAppCode, let appCode else { return nil }
  typealias Entry = @convention(c) () -> UnsafeRawPointer?
  guard let library = dlopen(appCode, RTLD_NOW), let entry = dlsym(library, "exact_app_libraries")
  else {
    fputs("exact: \(dlerror().map { String(cString: $0) } ?? "AppCode.dylib has no entry")\n", stderr)
    return nil
  }
  return unsafeBitCast(entry, to: Entry.self)()
}
func installAppCode(_ worker: UnsafeMutableRawPointer) -> Bool {
  guard hasAppCode else { return true }
  guard let libs = loadAppCodeLibraries() else { return false }
  return exact_app_libraries_install(worker, libs)
}
"#;

pub const NONE: &str = "let hasAppCode = false\n@inline(__always) func loadAppCodeLibraries() -> UnsafeRawPointer? { nil }\n@inline(__always) func installAppCode(_: UnsafeMutableRawPointer) -> Bool { true }\n";

/// Checks compiled app code on iOS (host support, minimum OS, grants, source ownership, and
/// `dataActor` disjointness) and returns its exported source names.
pub fn check_ios(
    app: &Path,
    plan: &exact_plan::Plan,
    manifest: &contract::Manifest,
    _origin: bool,
    _canvas: bool,
) -> Result<Vec<String>, String> {
    let langs = detect_all_for(app, Host::Ios)?;
    if langs.is_empty() {
        return Ok(Vec::new());
    }
    for (lang, _) in &langs {
        if let Some(req) = capabilities::minimum_os(lang.id(), Host::Ios) {
            let below = exact_apple_stamp::plist::minimum_os(manifest, Some(req.version)).is_err();
            reject_if!(below => req.refusal.into());
        }
    }
    grants(&manifest.json)?;
    check_service_grants(app, &manifest.json, Some(Host::Ios))?;
    let by_lang = check_all_sources_for(
        app,
        &exact_core_plan::app_sources(plan),
        "aarch64-apple-ios",
    )?;
    for name in manifest.data_actor() {
        if let Some((lang, _)) = by_lang
            .iter()
            .find(|(_, srcs)| srcs.iter().any(|s| s == &name))
        {
            let owner = lang.file_name();
            return Err(format!(
                "dataActor names `{name}`, which is exported by {owner}; remove `{name}` from dataActor.sources ({owner} keeps its own state) or export `{name}` from app.ts."
            ));
        }
    }
    Ok(by_lang.into_iter().flat_map(|(_, srcs)| srcs).collect())
}

pub struct Build<'a> {
    pub app: &'a Path,
    pub manifest: &'a serde_json::Value,
    /// Keeps what Cargo and the C compiler wrote for the next build.
    pub work: PathBuf,
    pub target: &'a str,
    pub minimum: &'a str,
    /// Pre-compiled host plan, avoiding a duplicate Contract compile on edits.
    pub plan: Option<&'a exact_plan::Plan>,
}

/// Objects, linker flags, and SwiftPM runtime assets produced by statically linking compiled
/// app code into an Apple `.app` bundle.
pub struct Linked {
    pub objects: Vec<PathBuf>,
    pub link_flags: Vec<String>,
    pub resource_bundles: Vec<PathBuf>,
    pub frameworks: Vec<PathBuf>,
}

/// Converts clang-style linker flags (e.g. `-ObjC`, `-weak_framework Name`) into flags accepted
/// by `swiftc` when linking an Apple app executable.
fn to_swiftc_link_flags(flags: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(flags.len());
    let mut iter = flags.iter();
    while let Some(flag) = iter.next() {
        if flag == "-ObjC" {
            out.push("-Xlinker".into());
            out.push("-ObjC".into());
        } else if flag == "-weak_framework" {
            if let Some(fw) = iter.next() {
                out.push("-Xlinker".into());
                out.push("-weak_framework".into());
                out.push("-Xlinker".into());
                out.push(fw.clone());
            }
        } else if let Some(rest) = flag.strip_prefix("-Wl,") {
            for part in rest.split(',') {
                out.push("-Xlinker".into());
                out.push(part.to_owned());
            }
        } else {
            out.push(flag.clone());
        }
    }
    out
}

impl<'a> Build<'a> {
    /// For the host that `exact dev ios` keeps.
    pub fn for_simulator(app: &'a Path, manifest: &'a serde_json::Value, work: PathBuf) -> Self {
        let minimum = manifest
            .pointer("/host/ios/minimumOS")
            .and_then(|v| v.as_str())
            .unwrap_or("16.0");
        Self {
            app,
            manifest,
            work,
            target: catalogue::target(true),
            minimum,
            plan: None,
        }
    }

    /// Puts the library into a development app after that was signed, so that an edit leaves the
    /// signed program as it is. Returns the files that the library was compiled from.
    pub fn bundle(&self, bundle: &Path) -> Result<Vec<PathBuf>, String> {
        let built = self.compile_bundle()?;
        self.copy_built(&built, bundle)?;
        Ok(built.files)
    }

    /// The library of a development app. The linker signs it.
    pub fn compile_bundle(&self) -> Result<Built, String> {
        self.compile_bundle_for_edit(None)
    }

    /// The development session keeps its compiler across saves. It starts on the first Kotlin edit.
    pub fn compile_bundle_for_edit(
        &self,
        compiler: Option<&mut KotlinNativeDevCompiler>,
    ) -> Result<Built, String> {
        let lock = lock_work(&self.work)?;
        let langs = self.languages()?;
        let expected = sources(self.app)?;
        let built_all = self.compile_all(&langs, false, &lock, compiler)?;
        let symbols: Vec<&str> = langs.iter().map(|l| l.entry_symbol()).collect();
        let entry = write_entry(&self.work, self.manifest, &symbols, &expected)?;
        let library = self.work.join("AppCode.dylib");
        let mut link = self.clang()?;
        link.args(["-dynamiclib", "-O1"]).arg(&entry);
        let mut files = Vec::new();
        let mut link_flags = declared_framework_flags(self.manifest, self.target)?;
        let mut resource_bundles = Vec::new();
        let mut frameworks = Vec::new();
        let multi = built_all.len() > 1;
        for (lang, built) in built_all {
            files.extend(built.files);
            link_flags.extend(built.link_flags);
            resource_bundles.extend(built.resource_bundles);
            frameworks.extend(built.frameworks);
            if multi {
                let obj = self.work.join(format!("AppCode_{}.o", lang.id()));
                let keep = [format!("_{}", lang.entry_symbol())];
                native_views::library::isolate(
                    &built.library,
                    self.target,
                    self.minimum,
                    &keep,
                    lang == Language::Rust,
                    false,
                    &obj,
                )?;
                link.arg(&obj);
            } else {
                link.arg(&built.library);
            }
        }
        if langs.contains(&Language::Swift) {
            let sdk = xcrun_sdk_path(apple_target(self.target)?.sdk)?;
            link.arg("-L").arg(sdk.join("usr/lib/swift"));
            if self.target.ends_with("-darwin") {
                link.args(["-L", "/usr/lib/swift", "-Wl,-rpath,/usr/lib/swift"]);
            }
        }
        if !frameworks.is_empty() {
            link.arg("-Wl,-rpath,@loader_path");
        }
        link.args(&link_flags)
            .args([
                "-Wl,-adhoc_codesign",
                "-Wl,-dead_strip",
                "-Wl,-exported_symbol,_exact_app_libraries",
            ])
            .args(["-install_name", "@rpath/AppCode.dylib", "-o"])
            .arg(&library);
        let label: Vec<_> = langs.iter().map(|l| l.file_name()).collect();
        run(link, &format!("link {}", label.join(", ")))?;
        Ok(Built {
            library,
            files,
            link_flags,
            resource_bundles,
            frameworks,
        })
    }

    pub fn copy_bundle(&self, library: &Path, bundle: &Path) -> Result<(), String> {
        let bundled = if apple_target(self.target)?.sdk == "macosx" {
            BUNDLED
        } else {
            IOS_BUNDLED
        };
        let to = bundle.join(bundled);
        let folder = to.parent().expect("a folder in the bundle");
        fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        fs::copy(library, &to).map_err(|e| format!("{}: {e}", to.display()))?;
        Ok(())
    }

    /// Copies a compiled development library together with any SwiftPM resource `.bundle`s and
    /// dynamic `.xcframework` slices into `bundle`, ad-hoc signing any newly embedded frameworks.
    pub fn copy_built(&self, built: &Built, bundle: &Path) -> Result<(), String> {
        self.copy_bundle(&built.library, bundle)?;
        if built.resource_bundles.is_empty() && built.frameworks.is_empty() {
            return Ok(());
        }
        let apple = apple_target(self.target)?;
        let triple = apple_triple(
            self.target,
            apple.swift_system,
            self.minimum,
            apple.simulator,
        );
        let mut ignored_args = Vec::new();
        self.stage_assets(
            &built.resource_bundles,
            &built.frameworks,
            bundle,
            &triple,
            &mut ignored_args,
        )?;
        let sign_base = if apple.sdk == "macosx" {
            bundle.join("Contents")
        } else {
            bundle.to_path_buf()
        };
        native_views::sign_frameworks(&sign_base, "-", false)?;
        Ok(())
    }

    /// Copies SwiftPM resource `.bundle`s and embeds dynamic `.xcframework` slices into `bundle`,
    /// appending the required `-Xlinker -rpath` flag when dynamic frameworks are present.
    pub fn stage_assets(
        &self,
        resource_bundles: &[PathBuf],
        frameworks: &[PathBuf],
        bundle: &Path,
        triple: &str,
        swiftc_args: &mut Vec<String>,
    ) -> Result<(), String> {
        if resource_bundles.is_empty() && frameworks.is_empty() {
            return Ok(());
        }
        let mac = triple.contains("-apple-macos");
        let resources_dir = if mac {
            bundle.join("Contents/Resources")
        } else {
            bundle.to_path_buf()
        };
        fs::create_dir_all(&resources_dir)
            .map_err(|e| format!("{}: {e}", resources_dir.display()))?;

        let mut all_bundles: Vec<PathBuf> = resource_bundles.to_vec();
        if !frameworks.is_empty() {
            let mut fw_map = BTreeMap::new();
            for fw in frameworks {
                let stem = fw
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .ok_or_else(|| format!("non-UTF-8 framework {}", fw.display()))?;
                fw_map.insert(stem.to_ascii_lowercase(), fw.clone());
            }
            let fw_root = if mac {
                bundle.join("Contents/Frameworks")
            } else {
                bundle.join("Frameworks")
            };
            for fw in fw_map.values() {
                if let Some(name) = fw.file_name() {
                    let existing = fw_root.join(name);
                    if existing.is_dir() && !existing.is_symlink() {
                        fs::remove_dir_all(&existing)
                            .map_err(|e| format!("{}: {e}", existing.display()))?;
                    }
                }
            }
            let mut embed_args = Vec::new();
            let static_res_dirs =
                native_views::embed_frameworks(&fw_map, &resources_dir, triple, &mut embed_args)?;
            for dir in static_res_dirs {
                if let Ok(entries) = fs::read_dir(&dir) {
                    for entry in entries.flatten() {
                        let p = entry.path();
                        if p.is_dir() && p.extension().is_some_and(|e| e == "bundle") {
                            all_bundles.push(p);
                        }
                    }
                }
            }
            if !embed_args.is_empty()
                && !swiftc_args
                    .windows(embed_args.len())
                    .any(|w| w == embed_args.as_slice())
            {
                swiftc_args.extend(embed_args);
            }
        }

        for src in all_bundles {
            let name = src
                .file_name()
                .ok_or_else(|| format!("resource bundle {} has no name", src.display()))?;
            let dst = resources_dir.join(name);
            if dst.is_symlink() {
                return Err(format!(
                    "resource bundle destination {} is a symlink",
                    dst.display()
                ));
            }
            if dst.is_dir() {
                fs::remove_dir_all(&dst).map_err(|e| format!("{}: {e}", dst.display()))?;
            }
            resident::copy_dir(&src, &dst, false).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// The objects, `swiftc` linker flags, resource `.bundle`s, and `.xcframework` slices for a
    /// static link into an Apple app. Each compiled library hides every name except its
    /// per-language entry symbol. Keeps DWARF line tables on macOS release links and on iOS
    /// release links when `EXACT_DEVICE_DSYM` is set so `dsymutil` captures compiled library
    /// symbols before the shipped executable is stripped.
    pub fn objects_with_assets(&self, release: bool) -> Result<Linked, String> {
        let keep_debug = release
            && (self.target.ends_with("-darwin")
                || std::env::var_os("EXACT_DEVICE_DSYM").is_some());
        self.objects_with_assets_and_debug(release, keep_debug)
    }

    pub fn objects_with_debug(
        &self,
        release: bool,
        keep_debug: bool,
    ) -> Result<(Vec<PathBuf>, Vec<String>), String> {
        let linked = self.objects_with_assets_and_debug(release, keep_debug)?;
        Ok((linked.objects, linked.link_flags))
    }

    pub fn objects_with_assets_and_debug(
        &self,
        release: bool,
        keep_debug: bool,
    ) -> Result<Linked, String> {
        let lock = lock_work(&self.work)?;
        let langs = self.languages()?;
        let expected = sources(self.app)?;
        let built_all = self.compile_all(&langs, release, &lock, None)?;
        let symbols: Vec<&str> = langs.iter().map(|l| l.entry_symbol()).collect();
        let entry = self.work.join("entry.o");
        let mut compile = self.clang()?;
        compile.args(["-c", if release { "-Os" } else { "-O1" }]);
        if keep_debug {
            compile.arg("-gline-tables-only");
        }
        compile.arg(write_entry(&self.work, self.manifest, &symbols, &expected)?);
        compile.arg("-o").arg(&entry);
        let label: Vec<_> = langs.iter().map(|l| l.file_name()).collect();
        run(
            compile,
            &format!("compile the entry of {}", label.join(", ")),
        )?;
        let mut out_objs = Vec::with_capacity(built_all.len() + 1);
        out_objs.push(entry);
        let mut raw_link_flags = declared_framework_flags(self.manifest, self.target)?;
        let mut resource_bundles = Vec::new();
        let mut frameworks = Vec::new();
        for (lang, built) in built_all {
            let object = if langs.len() == 1 {
                self.work.join("AppCode.o")
            } else {
                self.work.join(format!("AppCode_{}.o", lang.id()))
            };
            let calls = [format!("_{}", lang.entry_symbol())];
            native_views::library::isolate(
                &built.library,
                self.target,
                self.minimum,
                &calls,
                lang == Language::Rust,
                keep_debug,
                &object,
            )?;
            out_objs.push(object);
            raw_link_flags.extend(built.link_flags);
            resource_bundles.extend(built.resource_bundles);
            frameworks.extend(built.frameworks);
        }
        Ok(Linked {
            objects: out_objs,
            link_flags: to_swiftc_link_flags(&raw_link_flags),
            resource_bundles,
            frameworks,
        })
    }

    pub fn objects_with_flags(&self, release: bool) -> Result<(Vec<PathBuf>, Vec<String>), String> {
        let linked = self.objects_with_assets(release)?;
        Ok((linked.objects, linked.link_flags))
    }

    pub fn objects(&self, release: bool) -> Result<Vec<PathBuf>, String> {
        Ok(self.objects_with_flags(release)?.0)
    }

    fn languages(&self) -> Result<Vec<Language>, String> {
        let host = if self.target.ends_with("-darwin") {
            Host::Macos
        } else if self.target.ends_with("-watchos") || self.target.ends_with("-watchos-sim") {
            Host::Watchos
        } else {
            Host::Ios
        };
        let found = detect_all_for(self.app, host)?;
        if found.is_empty() {
            return Err(format!(
                "no compiled app code file in {}",
                self.app.display()
            ));
        }
        Ok(found.into_iter().map(|(lang, _)| lang).collect())
    }

    fn clang(&self) -> Result<Command, String> {
        let apple = apple_target(self.target)?;
        let triple = apple_triple(
            self.target,
            apple.clang_system,
            self.minimum,
            apple.simulator,
        );
        let mut clang = crate::tool_command("xcrun");
        clang.args(["--sdk", apple.sdk, "clang", "-target", &triple]);
        Ok(clang)
    }

    fn compile_all(
        &self,
        langs: &[Language],
        release: bool,
        lock: &WorkLock,
        mut compiler: Option<&mut KotlinNativeDevCompiler>,
    ) -> Result<Vec<(Language, Built)>, String> {
        let plans = if langs.iter().any(|l| l.needs_plans()) {
            let host = if self.target.ends_with("-darwin") {
                "macos"
            } else if self.target.ends_with("-watchos") || self.target.ends_with("-watchos-sim") {
                "watchos"
            } else {
                "ios"
            };
            Some(contract::app_code_plans(self.app, self.plan, Some(host))?)
        } else {
            None
        };
        self.package(plans.as_ref(), |package| {
            let mut out = Vec::with_capacity(langs.len());
            for &lang in langs {
                let built = match (lang, compiler.as_deref_mut()) {
                    (Language::Kotlin, Some(dev)) => package.build_kotlin_edit(dev, lock)?,
                    _ => package.build_lang_with_lock(lang, release, lock)?,
                };
                out.push((lang, built));
            }
            Ok(out)
        })
    }

    /// The files that the last development libraries were compiled from.
    pub fn files(&self) -> Vec<PathBuf> {
        self.package(None, |package| Ok(package.built_files(false)))
            .unwrap_or_default()
    }

    fn package<T>(
        &self,
        plans: Option<&exact_library_build::ContractPlans>,
        act: impl FnOnce(Package) -> Result<T, String>,
    ) -> Result<T, String> {
        act(Package {
            app: self.app,
            root: &root(),
            // Cargo does not compile again for another minimum.
            work: &self.work.join(self.minimum),
            target: self.target,
            crate_type: CrateType::StaticLib,
            env: &[(apple_target(self.target)?.min_env, self.minimum)],
            plans,
        })
    }
}

#[cfg(test)]
#[path = "app_code_tests.rs"]
mod tests;

fn declared_framework_flags(
    manifest: &serde_json::Value,
    target: &str,
) -> Result<Vec<String>, String> {
    let pointer = if target.ends_with("-darwin") {
        "/host/macos/frameworks"
    } else if target.contains("-apple-watchos") {
        "/host/watchos/frameworks"
    } else {
        "/host/ios/frameworks"
    };
    let Some(arr) = manifest.pointer(pointer).and_then(|v| v.as_array()) else {
        return Ok(Vec::new());
    };
    let mut flags = Vec::with_capacity(arr.len() * 2);
    for item in arr {
        let Some(name) = item.as_str() else {
            return Err(format!("{pointer} entries must be framework name strings"));
        };
        if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
            return Err(format!(
                "invalid system framework name `{name}` in {pointer}"
            ));
        }
        flags.push("-framework".into());
        flags.push(name.to_owned());
    }
    Ok(flags)
}
