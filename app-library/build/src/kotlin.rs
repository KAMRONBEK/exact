//! Kotlin compilation and checking for `app.kt` on Android/JVM, hostless `exact test` (via
//! `libjvm`), and browser WebAssembly. Reuses cached `exact-app.jar`, `exact-types.jar`, and
//! `wasm-klib` so edits recompile only `app.kt` and its entry (LLP 1279 D1, D4, D6).

use crate::{
    cached, codegen::ContractPlans, codegen_kotlin, codegen_packages, codegen_packages_kotlin,
    collect_ext, direct, direct_kotlin, env_value, fingerprint, ir, kotlin_maven, lock_work, run,
    write_changed, write_depfile, Built, CrateType, Language, Package,
};
use std::{
    collections::BTreeSet,
    env, fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};

pub(crate) const CP_SEP: &str = if cfg!(windows) { ";" } else { ":" };

pub(crate) struct KotlinTools {
    pub(crate) java_home: PathBuf,
    pub(crate) kotlin_home: PathBuf,
    pub(crate) java: PathBuf,
    pub(crate) javac: PathBuf,
    pub(crate) jar: PathBuf,
    pub(crate) kotlinc_js: PathBuf,
    pub(crate) compiler_jar: PathBuf,
    pub(crate) stdlib_jar: PathBuf,
    pub(crate) coroutines_jar: PathBuf,
    pub(crate) stdlib_wasm_klib: PathBuf,
}

impl KotlinTools {
    pub(crate) fn libjvm_path(&self) -> Option<PathBuf> {
        let candidates = if cfg!(target_os = "macos") {
            vec![
                self.java_home.join("lib/server/libjvm.dylib"),
                self.java_home.join("jre/lib/server/libjvm.dylib"),
            ]
        } else if cfg!(windows) {
            vec![self.java_home.join("bin/server/jvm.dll")]
        } else {
            vec![
                self.java_home.join("lib/server/libjvm.so"),
                self.java_home.join("jre/lib/server/libjvm.so"),
            ]
        };
        candidates.into_iter().find(|p| p.is_file())
    }
}

/// Locates installed JDK and Kotlin compilers from `EXACT_JAVA_HOME` and `EXACT_KOTLIN_HOME`
/// without downloading anything, returning one actionable sentence if either is missing.
pub(crate) fn find_kotlin_tools() -> Result<KotlinTools, String> {
    let env_path = |var: &str, msg: &str| {
        env::var_os(var)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .ok_or_else(|| msg.to_owned())
    };
    let java_home = env_path(
        "EXACT_JAVA_HOME",
        "Building app.kt requires Java (JDK 17+); install a JDK and set EXACT_JAVA_HOME to its home directory.",
    )?;
    let kotlin_home = env_path(
        "EXACT_KOTLIN_HOME",
        "Building app.kt requires Kotlin; install Kotlin (kotlinc) and set EXACT_KOTLIN_HOME to its directory.",
    )?;
    let ext = if cfg!(windows) { ".exe" } else { "" };
    let (java, javac, jar) = (
        java_home.join(format!("bin/java{ext}")),
        java_home.join(format!("bin/javac{ext}")),
        java_home.join(format!("bin/jar{ext}")),
    );
    if !java.is_file() {
        return Err(format!(
            "EXACT_JAVA_HOME ({}) does not contain bin/java; install a JDK and point EXACT_JAVA_HOME to it.",
            java_home.display()
        ));
    }
    let compiler_jar = kotlin_home.join("lib/kotlin-compiler.jar");
    let stdlib_jar = kotlin_home.join("lib/kotlin-stdlib.jar");
    if !kotlin_home.join("bin/kotlinc").is_file()
        || !stdlib_jar.is_file()
        || !compiler_jar.is_file()
    {
        return Err(format!(
            "EXACT_KOTLIN_HOME ({}) is missing bin/kotlinc, lib/kotlin-compiler.jar or lib/kotlin-stdlib.jar; install Kotlin and point EXACT_KOTLIN_HOME to it.",
            kotlin_home.display()
        ));
    }
    let coroutines_jar = kotlin_home.join("lib/kotlinx-coroutines-core-jvm.jar");
    Ok(KotlinTools {
        java_home,
        kotlin_home: kotlin_home.clone(),
        java,
        javac,
        jar,
        kotlinc_js: kotlin_home.join("bin/kotlinc-js"),
        compiler_jar,
        stdlib_jar,
        coroutines_jar,
        stdlib_wasm_klib: kotlin_home.join("lib/kotlin-stdlib-wasm-js.klib"),
    })
}

/// Locates the highest installed Android SDK `android.jar` for compiling `import android.*`.
pub(crate) fn find_android_jar() -> Option<PathBuf> {
    if let Some(p) = env::var_os("EXACT_ANDROID_JAR").map(PathBuf::from) {
        if p.is_file() {
            return Some(p);
        }
    }
    let mut sdk_candidates = Vec::new();
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Some(v) = env::var_os(var).filter(|v| !v.is_empty()) {
            sdk_candidates.push(PathBuf::from(v));
        }
    }
    if let Some(home) = env::var_os("HOME").map(PathBuf::from) {
        sdk_candidates.push(home.join("Library/Android/sdk"));
        sdk_candidates.push(home.join("Android/Sdk"));
    }
    for sdk in sdk_candidates {
        let platforms = sdk.join("platforms");
        if !platforms.is_dir() {
            continue;
        }
        let mut jars: Vec<(Vec<u64>, PathBuf)> = fs::read_dir(&platforms)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path().join("android.jar");
                if !p.is_file() {
                    return None;
                }
                let name = e.file_name().to_string_lossy().into_owned();
                let key: Vec<u64> = name
                    .split(|c: char| !c.is_ascii_digit())
                    .filter(|s| !s.is_empty())
                    .filter_map(|s| s.parse().ok())
                    .collect();
                Some((key, p))
            })
            .collect();
        jars.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        if let Some((_, jar)) = jars.pop() {
            return Some(jar);
        }
    }
    None
}

/// Discovers `app.kt`, all sibling `.kt` files directly in `app`, and explicit `code.kotlin.sources`.
pub(crate) fn collect_kotlin_sources(
    app: &Path,
    main_source: &Path,
    cfg: &kotlin_maven::KotlinConfig,
) -> Result<Vec<PathBuf>, String> {
    let clean = |p: PathBuf| crate::c::msvc_path(&p.canonicalize().unwrap_or(p));
    let main_canon = clean(main_source.to_path_buf());
    let mut out = vec![main_canon.clone()];
    let mut siblings = Vec::new();
    if let Ok(entries) = fs::read_dir(app) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("kt") {
                let canon = clean(p);
                if canon != main_canon {
                    siblings.push(canon);
                }
            }
        }
    }
    siblings.sort();
    for s in siblings {
        if !out.contains(&s) {
            out.push(s);
        }
    }
    for s in &cfg.sources {
        let canon = clean(s.clone());
        if !out.contains(&canon) {
            out.push(canon);
        }
    }
    Ok(out)
}

fn uses_kotlinx_coroutines(sources: &[PathBuf], cfg: &kotlin_maven::KotlinConfig) -> bool {
    if let Some(explicit) = cfg.coroutines {
        return explicit;
    }
    if cfg
        .dependencies
        .iter()
        .any(|d| d.contains("kotlinx-coroutines"))
    {
        return true;
    }
    for src in sources {
        if let Ok(text) = fs::read_to_string(src) {
            if text.contains("kotlinx.coroutines") {
                return true;
            }
        }
    }
    false
}

pub fn check_kotlin_tools() -> Result<(), String> {
    find_kotlin_tools().map(|_| ())
}

pub fn check_kotlin_wasm_tools() -> Result<(), String> {
    let tools = find_kotlin_tools()?;
    if !tools.kotlinc_js.is_file() || !tools.stdlib_wasm_klib.is_file() {
        let dir = tools
            .stdlib_wasm_klib
            .parent()
            .and_then(Path::parent)
            .unwrap_or(Path::new(""));
        return Err(format!(
            "Building app.kt for the web requires kotlinc-js and kotlin-stdlib-wasm-js.klib in EXACT_KOTLIN_HOME ({}); install Kotlin 2.5+ and point EXACT_KOTLIN_HOME to it.",
            dir.display()
        ));
    }
    Ok(())
}

/// Renders `(ExactTypes.kt, ExactEntry.kt / ExactWasmEntry.kt, AppIr)` from `plans` via the shared
/// language-neutral [`ir::AppIr`].
pub(crate) fn render_kotlin_generated(
    app: &Path,
    plans: &ContractPlans,
    is_jvm: bool,
) -> Result<(String, String, ir::AppIr), String> {
    let shapes = direct::contract_shapes(app)?;
    let target = if is_jvm {
        "aarch64-linux-android"
    } else {
        "wasm32-unknown-unknown"
    };
    let (decl, combined) = kotlin_exports(app, target)?;
    let direct_surface = direct_kotlin::inspect_kotlin_direct(&combined, &decl, &shapes)?;
    let decl = decl.for_entry(&crate::entry_path(app, Language::Kotlin));
    let app_ir = ir::build(plans, &decl, &direct_surface)?;
    let types_src = codegen_kotlin::render_kotlin_types(&app_ir, is_jvm);
    let entry_src = if is_jvm {
        codegen_kotlin::render_kotlin_jvm_entry(&app_ir)
    } else {
        codegen_kotlin::render_kotlin_wasm_entry(&app_ir)
    };
    Ok((
        crate::kotlin_scope::generated(app, types_src),
        crate::kotlin_scope::generated(app, entry_src),
        app_ir,
    ))
}

pub(crate) fn render_used_kotlin_packages(
    app: &Path,
    plans: Option<&ContractPlans>,
) -> Result<Option<String>, String> {
    let used = codegen_packages::used_packages(app, crate::Language::Kotlin, plans);
    if used.is_empty() {
        return Ok(None);
    }
    let src = codegen_packages_kotlin::render_packages_kotlin(&used)?;
    Ok(Some(crate::kotlin_scope::generated(app, src)))
}

/// Combined generated Kotlin source for cache-key stamping in `host_test.rs` and `web/`.
pub fn kotlin_types_source(app: &Path, plans: &ContractPlans) -> Result<String, String> {
    let (types, entry, _) = render_kotlin_generated(app, plans, true)?;
    let pkgs = render_used_kotlin_packages(app, Some(plans))?.unwrap_or_default();
    Ok(format!(
        "{types}\n// --- ENTRY ---\n{entry}\n// --- PACKAGES ---\n{pkgs}"
    ))
}

fn validated_kotlin_source(source: &Path) -> Result<PathBuf, String> {
    let source = source
        .canonicalize()
        .map_err(|e| format!("{}: {e}", source.display()))?;
    let text = fs::read_to_string(&source).map_err(|e| format!("{}: {e}", source.display()))?;
    let _ = direct_kotlin::parse_kotlin_export_header(&text)?;
    Ok(source)
}

pub(crate) fn run_kotlinc_jvm(
    tools: &KotlinTools,
    cp: &str,
    extra: &[&str],
    out_jar: &Path,
    sources: &[PathBuf],
    what: &str,
) -> Result<(), String> {
    let mut cmd = Command::new(&tools.java);
    cmd.args([
        "-XX:TieredStopAtLevel=1",
        "-XX:ReservedCodeCacheSize=256m",
        "-XX:+UseSerialGC",
        "-Xmx1G",
        "-cp",
    ])
    .arg(&tools.compiler_jar)
    .args([
        "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
        "-no-stdlib",
        "-no-reflect",
        "-jvm-target",
        "17",
    ])
    .args(extra)
    .args(["-cp", cp, "-d"])
    .arg(out_jar)
    .args(sources);
    run(cmd, what)
}

pub(crate) fn kotlinc_wasm(tools: &KotlinTools, libs: &str, out_dir: &Path, name: &str) -> Command {
    let mut cmd = Command::new(&tools.kotlinc_js);
    cmd.env("JAVA_HOME", &tools.java_home)
        .args([
            "-Xwasm",
            "-Xwasm-target=wasm-js",
            "-libraries",
            libs,
            "-ir-output-dir",
        ])
        .arg(out_dir)
        .args(["-ir-output-name", name, "-Xir-module-name", name]);
    cmd
}

/// Compiles tiny compile-only `android.app.{Application,Activity}` stubs so `exact-app.jar`
/// exposes typed Android platform handles without bundling Android SDK classes into the jar.
pub(crate) fn ensure_android_stubs_jar(
    work: &Path,
    tools: &KotlinTools,
) -> Result<PathBuf, String> {
    let sdk_out = work.join("kotlin-sdk");
    fs::create_dir_all(&sdk_out).map_err(|e| format!("{}: {e}", sdk_out.display()))?;
    let stubs_jar = sdk_out.join("android-stubs.jar");
    let stamp = fingerprint(&["android-stubs-v1"], &[&tools.java], &[])?;
    cached(
        &sdk_out.join("android-stubs.stamp"),
        &stamp,
        stubs_jar.is_file(),
        || {
            let src_dir = sdk_out.join("android-stubs-src/android/app");
            let cls_dir = sdk_out.join("android-stubs-cls");
            let _ = fs::remove_dir_all(&cls_dir);
            fs::create_dir_all(&src_dir).map_err(|e| format!("{}: {e}", src_dir.display()))?;
            fs::create_dir_all(&cls_dir).map_err(|e| format!("{}: {e}", cls_dir.display()))?;
            let app_java = src_dir.join("Application.java");
            let act_java = src_dir.join("Activity.java");
            write_changed(
                &app_java,
                "package android.app;\npublic class Application {}\n",
            )?;
            write_changed(
                &act_java,
                "package android.app;\npublic class Activity {}\n",
            )?;
            let javac = tools.java_home.join("bin/javac");
            let jar = tools.java_home.join("bin/jar");
            let mut c = Command::new(&javac);
            c.args(["--release", "17", "-d"])
                .arg(&cls_dir)
                .arg(&app_java)
                .arg(&act_java);
            run(c, "compile Android handle stubs")?;
            let mut j = Command::new(&jar);
            j.args(["cf"])
                .arg(&stubs_jar)
                .arg("-C")
                .arg(&cls_dir)
                .arg(".");
            run(j, "archive Android handle stubs")?;
            Ok(())
        },
    )?;
    Ok(stubs_jar)
}

pub(crate) fn ensure_exact_app_jar(
    root: &Path,
    work: &Path,
    tools: &KotlinTools,
) -> Result<PathBuf, String> {
    let sdk_out = work.join("kotlin-sdk");
    fs::create_dir_all(&sdk_out).map_err(|e| format!("{}: {e}", sdk_out.display()))?;
    let sdk_jar = sdk_out.join("exact-app.jar");
    let stubs_jar = ensure_android_stubs_jar(work, tools)?;
    let kotlin_root = root.join("app-library/kotlin");
    let mut sources = collect_ext(&kotlin_root.join("src/common"), "kt")?;
    sources.extend(collect_ext(&kotlin_root.join("src/jvm"), "kt")?);
    let stamp = fingerprint(
        &["jvm-17-v2-handles"],
        &[
            &tools.java,
            &tools.compiler_jar,
            &tools.stdlib_jar,
            &stubs_jar,
        ],
        &sources,
    )?;
    cached(
        &sdk_out.join("jvm.stamp"),
        &stamp,
        sdk_jar.is_file(),
        || {
            let cp = format!(
                "{}{CP_SEP}{}",
                tools.stdlib_jar.display(),
                stubs_jar.display()
            );
            run_kotlinc_jvm(
                tools,
                &cp,
                &["-Werror"],
                &sdk_jar,
                &sources,
                "compile exact.app (Kotlin)",
            )
        },
    )?;
    Ok(sdk_jar)
}

fn ensure_exact_coroutines_jar(
    root: &Path,
    work: &Path,
    sdk_jar: &Path,
    tools: &KotlinTools,
    coroutines_jar: &Path,
) -> Result<PathBuf, String> {
    let sdk_out = work.join("kotlin-sdk");
    fs::create_dir_all(&sdk_out).map_err(|e| format!("{}: {e}", sdk_out.display()))?;
    let coro_out = sdk_out.join("exact-coroutines.jar");
    let src = root.join("app-library/kotlin/src/coroutines/ExactCoroutines.kt");
    let stamp = fingerprint(
        &["jvm-17-coroutines-v1"],
        &[
            &tools.java,
            &tools.compiler_jar,
            &tools.stdlib_jar,
            sdk_jar,
            coroutines_jar,
        ],
        &[src.clone()],
    )?;
    cached(
        &sdk_out.join("coroutines.stamp"),
        &stamp,
        coro_out.is_file(),
        || {
            let cp = format!(
                "{}{CP_SEP}{}{CP_SEP}{}",
                sdk_jar.display(),
                coroutines_jar.display(),
                tools.stdlib_jar.display()
            );
            run_kotlinc_jvm(
                tools,
                &cp,
                &["-Werror"],
                &coro_out,
                &[src.clone()],
                "compile exact.app coroutines bridge (Kotlin)",
            )
        },
    )?;
    Ok(coro_out)
}

/// True if `jar` is `kotlinx-coroutines-core-jvm` (by name or ZIP entry), preventing duplicate
/// `kotlinx.coroutines` classes in R8 when an app provides a renamed local JAR.
fn jar_provides_coroutines(jar: &Path) -> bool {
    if jar
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|n| n.starts_with("kotlinx-coroutines-core-jvm"))
    {
        return true;
    }
    const MARKER: &[u8] = b"kotlinx/coroutines/CoroutineDispatcher.class";
    fs::read(jar).is_ok_and(|bytes| bytes.windows(MARKER.len()).any(|w| w == MARKER))
}

fn write_android_dependencies(
    path: &Path,
    artifacts: &[kotlin_maven::StagedArtifact],
) -> Result<(), String> {
    if artifacts.is_empty() {
        return Ok(());
    }
    let doc = serde_json::json!({ "version": 1, "artifacts": artifacts });
    let text = serde_json::to_string_pretty(&doc)
        .map_err(|e| format!("serialize kotlin-deps.json: {e}"))?;
    write_changed(path, &(text + "\n"))?;
    Ok(())
}

/// Local archives and the lock file that pins downloaded Android dependencies.
pub fn android_dependency_inputs(app: &Path) -> Result<Vec<PathBuf>, String> {
    let cfg = kotlin_maven::load_kotlin_config(app, "aarch64-linux-android")?;
    let mut inputs = cfg.local_jars;
    if !cfg.dependencies.is_empty() {
        inputs.push(
            app.canonicalize()
                .map_err(|e| e.to_string())?
                .join(kotlin_maven::LOCK_FILE),
        );
    }
    Ok(inputs)
}

/// Resolve the APK inputs without compiling app.kt. The caller supplies a fresh
/// directory so no app JAR from an earlier plan can reach the shrinker.
pub fn stage_android_dependencies(
    app: &Path,
    stage: &Path,
    work: &Path,
    jar: &Path,
    release: bool,
) -> Result<(), String> {
    let target = "aarch64-linux-android";
    let cfg = kotlin_maven::load_kotlin_config(app, target)?;
    if cfg.dependencies.is_empty() && cfg.local_jars.is_empty() {
        return Ok(());
    }
    let deps = kotlin_maven::resolve_dependencies(app, work, jar, &cfg, target, release)?;
    fs::create_dir_all(stage).map_err(|e| format!("{}: {e}", stage.display()))?;
    write_android_dependencies(&stage.join("kotlin-deps.json"), &deps.artifacts)
}

struct PreparedJvmInputs {
    all_sources: crate::kotlin_scope::Sources,
    compile_cp: String,
    extra_flags: Vec<String>,
    runtime_jars: Vec<PathBuf>,
    jni_libs: std::collections::BTreeMap<String, Vec<PathBuf>>,
    artifacts: Vec<kotlin_maven::StagedArtifact>,
    watch_files: Vec<PathBuf>,
}

fn prepare_kotlin_jvm_inputs(
    app: &Path,
    root: &Path,
    work: &Path,
    target: &str,
    main_source: &Path,
    sdk_jar: &Path,
    types_jar: Option<&Path>,
    plans: Option<&ContractPlans>,
    tools: &KotlinTools,
    release: bool,
    override_android_jar: Option<&Path>,
) -> Result<PreparedJvmInputs, String> {
    let cfg = kotlin_maven::load_kotlin_config(app, target)?;
    let all_sources = collect_kotlin_sources(app, main_source, &cfg)?;
    let mut deps =
        kotlin_maven::resolve_dependencies(app, work, &tools.jar, &cfg, target, release)?;
    let (mut extra_flags, plugin_rt_jars) =
        kotlin_maven::resolve_kotlin_plugins(app, &tools.kotlin_home, &cfg.plugins)?;
    extra_flags.extend(cfg.flags.clone());

    let mut runtime_jars = Vec::new();
    if let Some(pkg_src) = render_used_kotlin_packages(app, plans)? {
        let pkgs_out = work
            .join("kotlin")
            .join(target)
            .join(if release { "release" } else { "debug" })
            .join("packages");
        let pkgs_jar = codegen_packages_kotlin::ensure_exact_packages_jar(
            &pkgs_out, sdk_jar, tools, &pkg_src,
        )?;
        runtime_jars.push(pkgs_jar);
    }
    let need_coro = uses_kotlinx_coroutines(&all_sources, &cfg);
    if need_coro {
        let user_coro = deps
            .classpath_jars
            .iter()
            .find(|p| jar_provides_coroutines(p))
            .cloned();
        let coro_core = if let Some(jar) = user_coro {
            jar
        } else {
            if !tools.coroutines_jar.is_file() {
                return Err(format!(
                    "app.kt imports kotlinx.coroutines, but {} was not found in EXACT_KOTLIN_HOME.",
                    tools.coroutines_jar.display()
                ));
            }
            let bytes = fs::read(&tools.coroutines_jar)
                .map_err(|e| format!("{}: {e}", tools.coroutines_jar.display()))?;
            let digest = kotlin_maven::sha256_hex(&bytes);
            let extract_root = work.join("kotlin-maven-extracted");
            let mut coro_dep = kotlin_maven::ResolvedKotlinDeps::default();
            kotlin_maven::ingest_artifact(
                &tools.coroutines_jar,
                "jar",
                &digest,
                &extract_root,
                &tools.jar,
                &mut coro_dep,
            )?;
            deps.artifacts.extend(coro_dep.artifacts);
            runtime_jars.push(tools.coroutines_jar.clone());
            tools.coroutines_jar.clone()
        };
        let bridge_jar = ensure_exact_coroutines_jar(root, work, sdk_jar, tools, &coro_core)?;
        runtime_jars.push(bridge_jar);
    }
    runtime_jars.extend(plugin_rt_jars);
    runtime_jars.extend(deps.classpath_jars);

    let mut cp_parts: Vec<String> = vec![sdk_jar.display().to_string()];
    if let Some(tjar) = types_jar {
        cp_parts.push(tjar.display().to_string());
    }
    for j in &runtime_jars {
        cp_parts.push(j.display().to_string());
    }
    cp_parts.push(tools.stdlib_jar.display().to_string());

    if let Some(ajar) = override_android_jar {
        cp_parts.push(ajar.display().to_string());
    } else if target.contains("android") {
        if let Some(ajar) = find_android_jar() {
            cp_parts.push(ajar.display().to_string());
        } else {
            let stubs_jar = ensure_android_stubs_jar(work, tools)?;
            cp_parts.push(stubs_jar.display().to_string());
        }
    } else {
        let stubs_jar = ensure_android_stubs_jar(work, tools)?;
        cp_parts.push(stubs_jar.display().to_string());
    }

    let mut watch_set = BTreeSet::new();
    for s in &all_sources {
        watch_set.insert(s.clone());
    }
    for w in cfg.watch {
        watch_set.insert(w);
    }
    for w in deps.watch_files {
        watch_set.insert(w);
    }
    Ok(PreparedJvmInputs {
        all_sources: crate::kotlin_scope::sources(app, &work.join("kotlin"), &all_sources)?,
        compile_cp: cp_parts.join(CP_SEP),
        extra_flags,
        runtime_jars,
        jni_libs: deps.jni_libs,
        artifacts: deps.artifacts,
        watch_files: watch_set.into_iter().collect(),
    })
}

fn ensure_exact_types_jar(
    types_out: &Path,
    sdk_jar: &Path,
    tools: &KotlinTools,
    types_src: &str,
) -> Result<PathBuf, String> {
    fs::create_dir_all(types_out).map_err(|e| format!("{}: {e}", types_out.display()))?;
    let types_kt = types_out.join("ExactTypes.kt");
    let types_jar = types_out.join("exact-types.jar");
    write_changed(&types_kt, types_src)?;
    let stamp = fingerprint(
        &["kt-types-jvm-17", types_src],
        &[sdk_jar, &tools.compiler_jar, &tools.stdlib_jar],
        &[],
    )?;
    cached(
        &types_out.join("stamp"),
        &stamp,
        types_jar.is_file(),
        || {
            let cp = format!(
                "{}{CP_SEP}{}",
                sdk_jar.display(),
                tools.stdlib_jar.display()
            );
            run_kotlinc_jvm(
                tools,
                &cp,
                &[],
                &types_jar,
                &[types_kt.clone()],
                "compile ExactTypes.kt",
            )
        },
    )?;
    Ok(types_jar)
}

fn ensure_exact_types_wasm_klib(
    types_out: &Path,
    sdk_klib: &Path,
    tools: &KotlinTools,
    types_src: &str,
) -> Result<PathBuf, String> {
    let klib_dir = types_out.join("klib");
    fs::create_dir_all(&klib_dir).map_err(|e| format!("{}: {e}", klib_dir.display()))?;
    let types_kt = types_out.join("ExactTypes.kt");
    write_changed(&types_kt, types_src)?;
    let sdk_stamp = sdk_klib
        .parent()
        .and_then(|p| fs::read_to_string(p.join("wasm.stamp")).ok())
        .unwrap_or_default();
    let stamp = fingerprint(
        &["kt-types-wasm", &sdk_stamp, types_src],
        &[
            &tools.kotlinc_js,
            &tools.compiler_jar,
            &tools.stdlib_wasm_klib,
        ],
        &[],
    )?;
    cached(
        &types_out.join("wasm.stamp"),
        &stamp,
        klib_dir.join("default").is_dir(),
        || {
            let _ = fs::remove_dir_all(&klib_dir);
            fs::create_dir_all(&klib_dir).map_err(|e| format!("{}: {e}", klib_dir.display()))?;
            let libs = format!(
                "{}{CP_SEP}{}",
                tools.stdlib_wasm_klib.display(),
                sdk_klib.display()
            );
            let mut cmd = kotlinc_wasm(tools, &libs, &klib_dir, "exact_types_wasm");
            cmd.arg("-nopack").arg(&types_kt);
            run(cmd, "compile ExactTypes.kt (wasm)")
        },
    )?;
    Ok(klib_dir)
}

impl Package<'_> {
    pub(crate) fn check_kotlin(&self, source: &Path, release: bool) -> Result<(), String> {
        if crate::kotlin_native::uses_kotlin_native(self.target, self.crate_type) {
            return self.check_kotlin_native(source, release);
        }
        let plans = self
            .plans
            .ok_or_else(|| "app.kt requires compiled Contract plans for exact.types.".to_owned())?;
        let tools = find_kotlin_tools()?;
        let source = validated_kotlin_source(source)?;
        let out_dir = self.work.join("kotlin").join(self.target).join("check");
        fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;
        let sdk_jar = ensure_exact_app_jar(self.root, self.work, &tools)?;
        let (types_src, entry_src, _) = render_kotlin_generated(self.app, plans, true)?;
        let types_jar =
            ensure_exact_types_jar(&out_dir.join("types"), &sdk_jar, &tools, &types_src)?;
        let entry_kt = out_dir.join("ExactEntry.kt");
        write_changed(&entry_kt, &entry_src)?;
        let prepared = prepare_kotlin_jvm_inputs(
            self.app,
            self.root,
            self.work,
            self.target,
            &source,
            &sdk_jar,
            Some(&types_jar),
            Some(plans),
            &tools,
            release,
            None,
        )?;
        let check_jar = out_dir.join("check.jar");
        let mut kt_sources = prepared.all_sources.paths.clone();
        kt_sources.push(entry_kt);
        let extra_refs: Vec<&str> = prepared.extra_flags.iter().map(String::as_str).collect();
        run_kotlinc_jvm(
            &tools,
            &prepared.compile_cp,
            &extra_refs,
            &check_jar,
            &kt_sources,
            "check app.kt",
        )
        .map_err(|e| prepared.all_sources.diagnostic(e))
    }

    pub(crate) fn build_kotlin(
        &self,
        release: bool,
        source: &Path,
        symbol: &str,
    ) -> Result<Built, String> {
        if self.target.starts_with("wasm32") {
            return self.build_kotlin_wasm(release, source);
        }
        if crate::kotlin_native::uses_kotlin_native(self.target, self.crate_type) {
            return self.build_kotlin_native(release, source, symbol);
        }
        self.build_kotlin_jvm(release, source, symbol)
    }

    pub(super) fn build_kotlin_jvm(
        &self,
        release: bool,
        source: &Path,
        symbol: &str,
    ) -> Result<Built, String> {
        let plans = self
            .plans
            .ok_or_else(|| "app.kt requires compiled Contract plans for exact.types.".to_owned())?;
        let tools = find_kotlin_tools()?;
        let mode = if release { "release" } else { "debug" };
        let out_dir = self.work.join("kotlin").join(self.target).join(mode);
        fs::create_dir_all(&out_dir).map_err(|e| format!("{}: {e}", out_dir.display()))?;

        let source = validated_kotlin_source(source)?;
        let sdk_jar = ensure_exact_app_jar(self.root, self.work, &tools)?;
        let (types_src, entry_src, app_ir) = render_kotlin_generated(self.app, plans, true)?;
        let types_jar =
            ensure_exact_types_jar(&out_dir.join("types"), &sdk_jar, &tools, &types_src)?;
        let entry_kt = out_dir.join("ExactEntry.kt");
        write_changed(&entry_kt, &entry_src)?;
        let prepared = prepare_kotlin_jvm_inputs(
            self.app,
            self.root,
            self.work,
            self.target,
            &source,
            &sdk_jar,
            Some(&types_jar),
            Some(plans),
            &tools,
            release,
            None,
        )?;
        let app_jar = out_dir.join("app.jar");
        let mut kt_sources = prepared.all_sources.paths.clone();
        kt_sources.push(entry_kt);
        let extra_refs: Vec<&str> = prepared.extra_flags.iter().map(String::as_str).collect();
        run_kotlinc_jvm(
            &tools,
            &prepared.compile_cp,
            &extra_refs,
            &app_jar,
            &kt_sources,
            "compile app.kt",
        )
        .map_err(|e| prepared.all_sources.diagnostic(e))?;

        // Stage JARs, ProGuard rules, and AAR JNI `.so` files cleanly into `$work/kotlin/`
        // (clearing stale files from earlier builds so removed dependencies add zero bytes, P9).
        let stage_dir = self.work.join("kotlin");
        fs::create_dir_all(&stage_dir).map_err(|e| format!("{}: {e}", stage_dir.display()))?;
        if let Ok(entries) = fs::read_dir(&stage_dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_file() && p.extension().and_then(|s| s.to_str()) == Some("jar") {
                    let _ = fs::remove_file(p);
                }
            }
        }
        let pg_dir = stage_dir.join("proguard");
        let jni_dir = stage_dir.join("jni");
        let deps_manifest = stage_dir.join("kotlin-deps.json");
        let _ = fs::remove_dir_all(&pg_dir);
        let _ = fs::remove_dir_all(&jni_dir);
        let _ = fs::remove_file(&deps_manifest);

        let staged_sdk = stage_dir.join("exact-app.jar");
        let staged_types = stage_dir.join("exact-types.jar");
        let staged_app = stage_dir.join("app.jar");
        fs::copy(&sdk_jar, &staged_sdk).map_err(|e| format!("copy exact-app.jar: {e}"))?;
        fs::copy(&types_jar, &staged_types).map_err(|e| format!("copy exact-types.jar: {e}"))?;
        fs::copy(&app_jar, &staged_app).map_err(|e| format!("copy app.jar: {e}"))?;
        let mut staged_jars = vec![staged_sdk, staged_types, staged_app];
        let mut src_to_staged: std::collections::BTreeMap<PathBuf, PathBuf> =
            std::collections::BTreeMap::new();
        for (i, rjar) in prepared.runtime_jars.iter().enumerate() {
            let name = rjar
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("dep.jar");
            let dest = stage_dir.join(format!("dep-{i:02}-{name}"));
            fs::copy(rjar, &dest).map_err(|e| format!("copy {}: {e}", rjar.display()))?;
            src_to_staged.insert(rjar.clone(), dest.clone());
            staged_jars.push(dest);
        }
        for (abi, libs) in &prepared.jni_libs {
            let abi_dir = jni_dir.join(abi);
            fs::create_dir_all(&abi_dir).map_err(|e| format!("{}: {e}", abi_dir.display()))?;
            for so in libs {
                if let Some(name) = so.file_name() {
                    let dest = abi_dir.join(name);
                    fs::copy(so, &dest).map_err(|e| format!("copy {}: {e}", so.display()))?;
                }
            }
        }
        let mut artifacts = prepared.artifacts;
        for artifact in &mut artifacts {
            for jar in &mut artifact.jars {
                if let Some(staged) = src_to_staged.get(jar) {
                    *jar = staged.clone();
                }
            }
        }
        write_android_dependencies(&deps_manifest, &artifacts)?;

        let is_hostless_cdylib =
            self.crate_type == CrateType::Cdylib && !self.target.contains("android");
        let hostless_jars: Option<Vec<PathBuf>> = if is_hostless_cdylib {
            let mut jars = Vec::with_capacity(staged_jars.len() + 1);
            for p in &staged_jars {
                jars.push(p.canonicalize().unwrap_or_else(|_| p.clone()));
            }
            jars.push(
                tools
                    .stdlib_jar
                    .canonicalize()
                    .unwrap_or_else(|_| tools.stdlib_jar.clone()),
            );
            Some(jars)
        } else {
            None
        };
        let libjvm = if is_hostless_cdylib {
            let p = tools.libjvm_path().ok_or_else(|| {
                format!(
                    "EXACT_JAVA_HOME ({}) is missing lib/server/libjvm; hostless app.kt requires a full JDK.",
                    tools.java_home.display()
                )
            })?;
            Some(p.canonicalize().unwrap_or(p))
        } else {
            None
        };

        let entry_c_src = codegen_kotlin::render_kotlin_jni_entry_c(
            &app_ir,
            hostless_jars.as_deref(),
            libjvm.as_deref(),
            crate::kotlin_scope::namespace(self.app).as_deref(),
        );
        let entry_c = out_dir.join("exact_kotlin_entry.c");
        write_changed(&entry_c, &entry_c_src)?;

        let shim_dir = self.root.join("app-library/kotlin/shim");
        let lower = self.target.replace('-', "_");
        let cc_bin = env_value(self.env, &format!("CC_{lower}")).unwrap_or("clang");
        let ar_bin = env_value(self.env, &format!("AR_{lower}")).unwrap_or("ar");

        let shim_o = out_dir.join("exact_kotlin_entry.o");
        let mut cc = Command::new(cc_bin);
        cc.arg(format!("-Dexact_library_kotlin={symbol}"));
        cc.args([
            "-std=c11",
            "-fPIC",
            "-ffunction-sections",
            "-fdata-sections",
        ])
        .arg(if release { "-O2" } else { "-O0" })
        .arg("-I")
        .arg(self.root.join("app-library/abi/include"))
        .arg("-I")
        .arg(&shim_dir);
        if !self.target.contains("android") {
            let jni_inc = tools.java_home.join("include");
            let md = if cfg!(target_os = "macos") {
                "darwin"
            } else {
                "linux"
            };
            cc.arg("-I").arg(&jni_inc).arg("-I").arg(jni_inc.join(md));
        }
        cc.arg("-c").arg(&entry_c).arg("-o").arg(&shim_o);
        run(cc, "compile Kotlin JNI shim")?;

        let library = out_dir.join(self.crate_type.artifact(self.target));
        let _ = fs::remove_file(&library);
        if self.crate_type == CrateType::Cdylib {
            let mut link = Command::new(cc_bin);
            if self.target.contains("apple") {
                link.args([
                    "-dynamiclib",
                    "-O1",
                    "-Wl,-adhoc_codesign",
                    "-Wl,-dead_strip",
                    "-Wl,-exported_symbol,_exact_library_kotlin",
                ]);
            } else {
                link.args(["-shared", "-O1", "-ldl", "-lm"]);
            }
            link.arg(&shim_o).arg("-o").arg(&library);
            run(link, "link app.kt shim")?;
        } else {
            let mut ar = Command::new(ar_bin);
            ar.arg("rcs").arg(&library).arg(&shim_o);
            run(ar, "archive app.kt shim")?;
        }

        let mut files = prepared.watch_files;
        for cf in &plans.contract_files {
            let canon = cf.canonicalize().unwrap_or_else(|_| cf.clone());
            if !files.contains(&canon) {
                files.push(canon);
            }
        }
        write_depfile(&library, files.iter().map(PathBuf::as_path))?;
        Ok(Built {
            library,
            files,
            link_flags: Vec::new(),
            resource_bundles: Vec::new(),
            frameworks: Vec::new(),
        })
    }

    fn build_kotlin_wasm(&self, release: bool, source: &Path) -> Result<Built, String> {
        let plans = self
            .plans
            .ok_or_else(|| "app.kt requires compiled Contract plans for exact.types.".to_owned())?;
        check_kotlin_wasm_tools()?;
        let tools = find_kotlin_tools()?;
        let mode = if release { "release" } else { "debug" };
        let out_dir = self.work.join("kotlin").join(self.target).join(mode);
        let app_klib_dir = out_dir.join("app-klib");
        fs::create_dir_all(&app_klib_dir)
            .map_err(|e| format!("{}: {e}", app_klib_dir.display()))?;

        let source = validated_kotlin_source(source)?;
        let cfg = kotlin_maven::load_kotlin_config(self.app, self.target)?;
        let all_sources = collect_kotlin_sources(self.app, &source, &cfg)?;
        let (plugin_flags, _) =
            kotlin_maven::resolve_kotlin_plugins(self.app, &tools.kotlin_home, &cfg.plugins)?;
        let sdk_klib_dir = ensure_exact_app_wasm_klib(self.root, self.work, &tools)?;
        let (types_src, entry_src, _) = render_kotlin_generated(self.app, plans, false)?;
        let types_klib_dir = ensure_exact_types_wasm_klib(
            &out_dir.join("types"),
            &sdk_klib_dir,
            &tools,
            &types_src,
        )?;
        let entry_path = out_dir.join("ExactWasmEntry.kt");
        write_changed(&entry_path, &entry_src)?;

        let mut lib_parts = vec![
            tools.stdlib_wasm_klib.display().to_string(),
            sdk_klib_dir.display().to_string(),
            types_klib_dir.display().to_string(),
        ];
        if let Some(pkg_src) = render_used_kotlin_packages(self.app, Some(plans))? {
            let pkg_klib_dir = codegen_packages_kotlin::ensure_exact_packages_wasm_klib(
                &out_dir.join("packages"),
                &sdk_klib_dir,
                &tools,
                &pkg_src,
            )?;
            lib_parts.push(pkg_klib_dir.display().to_string());
        }
        let libs = lib_parts.join(CP_SEP);
        let mut compile = kotlinc_wasm(&tools, &libs, &app_klib_dir, "exact_app_code");
        let scoped = crate::kotlin_scope::sources(self.app, &out_dir, &all_sources)?;
        compile
            .arg("-nopack")
            .args(&plugin_flags)
            .args(&cfg.flags)
            .args(&scoped.paths)
            .arg(&entry_path);
        run(compile, "compile app.kt").map_err(|e| scoped.diagnostic(e))?;

        // Link with standardized Wasm exception handling (supported in Chrome and WebKit).
        let mut link = kotlinc_wasm(&tools, &libs, &out_dir, "exact_app_code");
        link.args([
            "-Xwasm-use-new-exception-proposal",
            "-Xir-produce-js",
            "-Xir-dce",
        ])
        .arg(format!("-Xinclude={}", app_klib_dir.display()));
        run(link, "link app.kt (wasm)")?;

        let library = out_dir.join(self.crate_type.artifact(self.target));
        let mut files = all_sources;
        for w in cfg.watch {
            if !files.contains(&w) {
                files.push(w);
            }
        }
        for cf in &plans.contract_files {
            let canon = cf.canonicalize().unwrap_or_else(|_| cf.clone());
            if !files.contains(&canon) {
                files.push(canon);
            }
        }
        write_depfile(&library, files.iter().map(PathBuf::as_path))?;
        Ok(Built {
            library,
            files,
            link_flags: Vec::new(),
            resource_bundles: Vec::new(),
            frameworks: Vec::new(),
        })
    }
}

pub(crate) fn ensure_exact_app_wasm_klib(
    root: &Path,
    work: &Path,
    tools: &KotlinTools,
) -> Result<PathBuf, String> {
    let sdk_root = work.join("kotlin-sdk");
    let sdk_out = sdk_root.join("wasm-klib");
    fs::create_dir_all(&sdk_out).map_err(|e| format!("{}: {e}", sdk_out.display()))?;

    let kotlin_root = root.join("app-library/kotlin");
    let mut sources = collect_ext(&kotlin_root.join("src/common"), "kt")?;
    sources.push(kotlin_root.join("src/wasm/Platform.kt"));
    let stamp = fingerprint(
        &["wasm-js-v2"],
        &[
            &tools.java,
            &tools.kotlinc_js,
            &tools.compiler_jar,
            &tools.stdlib_wasm_klib,
        ],
        &sources,
    )?;
    cached(
        &sdk_root.join("wasm.stamp"),
        &stamp,
        sdk_out.join("default").is_dir(),
        || {
            let _ = fs::remove_dir_all(&sdk_out);
            fs::create_dir_all(&sdk_out).map_err(|e| format!("{}: {e}", sdk_out.display()))?;
            let libs = tools.stdlib_wasm_klib.to_string_lossy();
            let mut cmd = kotlinc_wasm(tools, &libs, &sdk_out, "exact_app_wasm");
            cmd.arg("-nopack").args(&sources);
            run(cmd, "compile exact.app (Kotlin/Wasm)")
        },
    )?;
    Ok(sdk_out)
}

const WORKER_JAVA: &str = r#"import com.android.tools.r8.*;
import java.io.*;
import java.nio.charset.StandardCharsets;
import java.nio.file.Paths;
import java.util.*;
import org.jetbrains.kotlin.cli.common.ExitCode;
import org.jetbrains.kotlin.cli.jvm.K2JVMCompiler;

public final class ExactKotlinDevWorker {
    private static String encode(String s) { return s.replace("\r", "").replace("\n", "\\n"); }
    public static void main(String[] args) throws Exception {
        final PrintStream proto = System.out;
        BufferedReader in = new BufferedReader(new InputStreamReader(System.in, StandardCharsets.UTF_8));
        K2JVMCompiler compiler = new K2JVMCompiler();
        for (String line; (line = in.readLine()) != null; ) {
            if (line.isEmpty()) continue;
            ByteArrayOutputStream toolBuf = new ByteArrayOutputStream();
            PrintStream toolPs = new PrintStream(toolBuf, true, StandardCharsets.UTF_8);
            System.setOut(toolPs);
            System.setErr(toolPs);
            final StringBuilder d8Errors = new StringBuilder();
            try {
                String[] p = line.split("\t");
                String cp = p[0];
                List<String> kargs = new ArrayList<>(Arrays.asList(
                    "-no-stdlib", "-no-reflect", "-jvm-target", "17", "-cp", cp, "-d", p[2]
                ));
                kargs.addAll(Arrays.asList(p).subList(5, p.length));
                if (compiler.exec(toolPs, kargs.toArray(new String[0])) != ExitCode.OK) {
                    toolPs.flush();
                    proto.println("ERR\t" + encode(toolBuf.toString(StandardCharsets.UTF_8)));
                    proto.flush();
                    continue;
                }
                DiagnosticsHandler handler = new DiagnosticsHandler() {
                    @Override public void error(Diagnostic d) {
                        if (d8Errors.length() > 0) d8Errors.append('\n');
                        if (d.getOrigin() != null) d8Errors.append(d.getOrigin()).append(": ");
                        d8Errors.append(d.getDiagnosticMessage());
                    }
                    @Override public void warning(Diagnostic d) {}
                    @Override public void info(Diagnostic d) {}
                };
                D8Command.Builder b = D8Command.builder(handler)
                    .setMinApiLevel(Integer.parseInt(p[4]))
                    .addLibraryFiles(Paths.get(p[1]))
                    .addProgramFiles(Paths.get(p[2]))
                    .setOutput(Paths.get(p[3]), OutputMode.DexIndexed);
                for (String cpEntry : cp.split(java.util.regex.Pattern.quote(File.pathSeparator))) {
                    if (!cpEntry.isEmpty()) b.addClasspathFiles(Paths.get(cpEntry));
                }
                D8.run(b.build());
                proto.println("OK");
            } catch (Throwable t) {
                toolPs.flush();
                String msg = d8Errors.length() > 0
                    ? d8Errors.toString()
                    : (toolBuf.toString(StandardCharsets.UTF_8).trim() + "\n" + t).trim();
                proto.println("ERR\t" + encode(msg));
            }
            proto.flush();
        }
    }
}
"#;

/// Session-owned warm JVM worker that runs `K2JVMCompiler` + `D8` in-process for fast `app.kt`
/// reloads in `exact dev android`. Holds no process-wide state (P12) and shuts down on drop.
pub struct KotlinDevCompiler {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    root: PathBuf,
    work: PathBuf,
    d8_jar: PathBuf,
    android_jar: PathBuf,
}

enum WorkerOutcome {
    Ok,
    CompileError(String),
    Crashed(String),
}

impl KotlinDevCompiler {
    pub fn start(
        root: &Path,
        work: &Path,
        d8_jar: &Path,
        android_jar: &Path,
    ) -> Result<Self, String> {
        let _lock = lock_work(work)?;
        let tools = find_kotlin_tools()?;
        let _ = ensure_exact_app_jar(root, work, &tools)?;
        let (child, stdin, stdout) = Self::spawn_worker(work, d8_jar, &tools)?;
        Ok(Self {
            child,
            stdin,
            stdout,
            root: root.to_owned(),
            work: work.to_owned(),
            d8_jar: d8_jar.to_owned(),
            android_jar: android_jar.to_owned(),
        })
    }

    fn spawn_worker(
        work: &Path,
        d8_jar: &Path,
        tools: &KotlinTools,
    ) -> Result<(Child, ChildStdin, BufReader<ChildStdout>), String> {
        let worker_dir = work.join("kotlin-dev-worker");
        fs::create_dir_all(&worker_dir).map_err(|e| format!("{}: {e}", worker_dir.display()))?;
        let stamp = fingerprint(
            &[WORKER_JAVA],
            &[&tools.javac, &tools.java, &tools.compiler_jar, d8_jar],
            &[],
        )?;
        cached(
            &worker_dir.join("worker.stamp"),
            &stamp,
            worker_dir.join("ExactKotlinDevWorker.class").is_file(),
            || {
                let java_src = worker_dir.join("ExactKotlinDevWorker.java");
                fs::write(&java_src, WORKER_JAVA.as_bytes())
                    .map_err(|e| format!("{}: {e}", java_src.display()))?;
                let cp = format!(
                    "{}{CP_SEP}{}",
                    tools.compiler_jar.display(),
                    d8_jar.display()
                );
                let mut javac = Command::new(&tools.javac);
                javac
                    .args(["-cp", &cp, "-d"])
                    .arg(&worker_dir)
                    .arg(&java_src);
                run(javac, "compile Kotlin dev worker")
            },
        )?;

        let cp = format!(
            "{}{CP_SEP}{}{CP_SEP}{}",
            worker_dir.display(),
            tools.compiler_jar.display(),
            d8_jar.display()
        );
        let mut child = Command::new(&tools.java)
            .args([
                "-XX:TieredStopAtLevel=1",
                "-XX:ReservedCodeCacheSize=256m",
                "-XX:+UseSerialGC",
                "-Xmx512m",
                "-cp",
                &cp,
                "ExactKotlinDevWorker",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("start Kotlin dev worker: {e}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or("Kotlin dev worker stdin unavailable")?;
        let stdout = BufReader::new(
            child
                .stdout
                .take()
                .ok_or("Kotlin dev worker stdout unavailable")?,
        );
        Ok((child, stdin, stdout))
    }

    fn restart(&mut self, tools: &KotlinTools) -> Result<(), String> {
        let _ = self.child.kill();
        let _ = self.child.wait();
        (self.child, self.stdin, self.stdout) =
            Self::spawn_worker(&self.work, &self.d8_jar, tools)?;
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn kill_for_test(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn send_request(&mut self, line: &str) -> WorkerOutcome {
        if let Err(e) = self
            .stdin
            .write_all(line.as_bytes())
            .and_then(|()| self.stdin.flush())
        {
            return WorkerOutcome::Crashed(format!("send app.kt to Kotlin dev worker: {e}"));
        }
        let mut resp = String::new();
        match self.stdout.read_line(&mut resp) {
            Ok(0) => WorkerOutcome::Crashed("Kotlin dev worker exited unexpectedly".into()),
            Err(e) => WorkerOutcome::Crashed(format!("read Kotlin dev worker reply: {e}")),
            Ok(_) => match resp.trim_end_matches(['\r', '\n']) {
                "OK" => WorkerOutcome::Ok,
                other => {
                    let detail = other
                        .strip_prefix("ERR\t")
                        .unwrap_or(other)
                        .replace("\\n", "\n");
                    WorkerOutcome::CompileError(format!("compile app.kt:\n{detail}"))
                }
            },
        }
    }

    /// Compiles `app.kt` (plus any sibling `.kt` files, plugins, coroutines, and Maven deps)
    /// alongside generated `ExactTypes.kt` and `ExactEntry.kt` into `classes.dex` inside `dex_dir`.
    pub fn compile_dex(
        &mut self,
        app: &Path,
        plans: &ContractPlans,
        min_api: u32,
        dex_dir: &Path,
    ) -> Result<(PathBuf, Vec<PathBuf>), String> {
        let _lock = lock_work(&self.work)?;
        let source = validated_kotlin_source(&crate::entry_path(app, Language::Kotlin))?;
        let tools = find_kotlin_tools()?;
        let sdk_jar = ensure_exact_app_jar(&self.root, &self.work, &tools)?;

        let out_dir = self.work.join("kotlin-dev-edit");
        for dir in [&out_dir, dex_dir] {
            fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
        let (types_src, entry_src, _) = render_kotlin_generated(app, plans, true)?;
        let types_kt = out_dir.join("ExactTypes.kt");
        let entry_kt = out_dir.join("ExactEntry.kt");
        write_changed(&types_kt, &types_src)?;
        write_changed(&entry_kt, &entry_src)?;
        let prepared = prepare_kotlin_jvm_inputs(
            app,
            &self.root,
            &self.work,
            "aarch64-linux-android",
            &source,
            &sdk_jar,
            None,
            Some(plans),
            &tools,
            false,
            Some(&self.android_jar),
        )?;
        let app_jar = out_dir.join("app.jar");

        let mut parts: Vec<String> = vec![
            prepared.compile_cp,
            self.android_jar.display().to_string(),
            app_jar.display().to_string(),
            dex_dir.display().to_string(),
            min_api.to_string(),
        ];
        for flag in &prepared.extra_flags {
            parts.push(flag.clone());
        }
        parts.push(types_kt.display().to_string());
        for s in &prepared.all_sources.paths {
            parts.push(s.display().to_string());
        }
        parts.push(entry_kt.display().to_string());
        let line = format!("{}\n", parts.join("\t"));
        let mut outcome = self.send_request(&line);
        if matches!(outcome, WorkerOutcome::Crashed(_)) {
            self.restart(&tools)?;
            outcome = self.send_request(&line);
        }
        match outcome {
            WorkerOutcome::Ok => {
                let dex = dex_dir.join("classes.dex");
                if !dex.is_file() {
                    return Err("compile app.kt:\nD8 produced no classes.dex".into());
                }
                Ok((dex, prepared.watch_files))
            }
            WorkerOutcome::CompileError(err) => Err(prepared.all_sources.diagnostic(err)),
            WorkerOutcome::Crashed(err) => Err(format!("compile app.kt:\n{err}")),
        }
    }
}

impl Drop for KotlinDevCompiler {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(crate) fn kotlin_exports(
    app: &Path,
    target: &str,
) -> Result<(direct::ExportDecl, String), String> {
    let kt_path = app.join(Language::Kotlin.file_name());
    let text = fs::read_to_string(&kt_path).map_err(|e| format!("{}: {e}", kt_path.display()))?;
    let mut decl = direct_kotlin::parse_kotlin_export_header(&text)?;
    let cfg = kotlin_maven::load_kotlin_config(app, target)?;
    let sources = collect_kotlin_sources(app, &kt_path, &cfg)?;
    let mut combined = text;
    for extra in sources.iter().skip(1) {
        if let Ok(s) = fs::read_to_string(extra) {
            combined.push('\n');
            combined.push_str(&s);
        }
    }
    direct_kotlin::detect_kotlin_stream_sources(&combined, &mut decl);
    Ok((decl, combined))
}
