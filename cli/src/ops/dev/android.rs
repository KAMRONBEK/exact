//! `exact dev android` (LLP 1279 D2). An edit of `app.rs` alone compiles only that, puts the
//! library into the installed app and starts the app again at its page. Any other edit builds and
//! installs the app.

use super::{dev_cache, refused, InputWatch, SourceTarget};
use contract::Manifest;
use exact_android_tool::app_code;
use exact_diag::Diagnostic;
#[cfg(unix)]
use exact_op::Verdict;
#[cfg(unix)]
use std::process::Stdio;
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

type Refusals = Vec<Diagnostic>;

#[derive(Clone)]
struct Device {
    adb: PathBuf,
    serial: String,
    abi: &'static str,
}

/// The app on the device, as the last whole build made it.
struct Installed {
    package: String,
    minimum: u32,
    languages: Vec<app_code::Language>,
    /// What compiled app code answers there. The rest of the app was built for these.
    sources: Vec<String>,
    direct: Vec<(String, String)>,
}

use super::direct_fingerprint;

pub(super) struct AndroidRunner {
    compiler: Option<Box<contract::CompileSession>>,
    app: PathBuf,
    pub(super) generation: u64,
    pub(super) active: bool,
    device: Option<Device>,
    installed: Option<Installed>,
    /// What compiled app code was compiled from.
    code_files: Vec<PathBuf>,
    /// Session-owned warm JVM worker for fast `app.kt` reloads (P12: dropped with runner).
    kotlin_compiler: Option<app_code::KotlinDevCompiler>,
}

impl AndroidRunner {
    pub(super) fn new(app: PathBuf) -> Self {
        Self {
            app,
            generation: 0,
            active: false,
            device: None,
            installed: None,
            code_files: Vec::new(),
            kotlin_compiler: None,
            compiler: None,
        }
    }

    pub(super) fn launch(&mut self, inputs: &mut InputWatch) -> Result<(), Refusals> {
        self.active = true;
        // An edit during the first build starts another.
        self.observe(inputs);
        self.device = Some(find_device(&self.app).map_err(refusal)?);
        let launched = self.install(None);
        self.observe(inputs);
        launched
    }

    fn observe(&mut self, inputs: &mut InputWatch) {
        let entry = self.app.join("app.contract");
        let (built, mut paths) = self
            .compiler
            .get_or_insert_with(Default::default)
            .observe_source_paths(|session| {
                session.compile_path_ported_for_target(&entry, "android")
            });
        paths.extend_from_slice(&self.code_files);
        let target = self.device.as_ref().map(Device::target);
        let min = self.installed.as_ref().map_or(29, |i| i.minimum);
        paths.extend(app_code::c_headers(&self.app, target, min));
        inputs.observe(SourceTarget::Android, paths, built.is_ok());
    }

    pub(super) fn build_once(&self) -> Result<PathBuf, Refusals> {
        let abi = abis(&self.app).map_err(refusal)?[0];
        let work = dev_cache(&self.app, "dev-android").join("once");
        self.build(abi, &work)
    }

    pub(super) fn reload(&mut self, inputs: &mut InputWatch) -> Result<(), Refusals> {
        if !self.active {
            return Ok(());
        }
        let reloaded = self.build_again(inputs);
        self.observe(inputs);
        reloaded
    }

    fn build_again(&mut self, inputs: &mut InputWatch) -> Result<(), Refusals> {
        let only_code = inputs.changed().is_some_and(|changed| {
            !changed.is_empty() && changed.iter().all(|path| self.code_files.contains(path))
        });
        if only_code {
            if let Some(done) = self.reload_app_code(inputs) {
                return done.map_err(refusal);
            }
        }
        self.install(Some(inputs))
    }

    fn work(&self, device: &Device) -> PathBuf {
        let name = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
        let serial: String = device.serial.chars().map(name).collect();
        dev_cache(&self.app, "dev-android").join(serial)
    }

    fn ensure_kotlin_compiler(
        &mut self,
        code_work: &Path,
    ) -> Result<&mut app_code::KotlinDevCompiler, String> {
        if self.kotlin_compiler.is_none() {
            let d8 = app_code::find_d8_jar()?;
            let android_jar = app_code::find_android_jar()?;
            let root = resolve_android_root(&self.app)?;
            let worker = app_code::KotlinDevCompiler::start(&root, code_work, &d8, &android_jar)?;
            self.kotlin_compiler = Some(worker);
        }
        Ok(self.kotlin_compiler.as_mut().expect("initialized above"))
    }

    /// `None` means that the edit needs a whole build.
    fn reload_app_code(&mut self, inputs: &mut InputWatch) -> Option<Result<(), String>> {
        let (device, installed) = (self.device.clone()?, self.installed.as_ref()?);
        let langs: Vec<_> = match app_code::detect_all_for(&self.app, app_code::Host::Android) {
            Ok(found) => {
                let ls: Vec<_> = found.into_iter().map(|(l, _)| l).collect();
                if ls == installed.languages && !ls.is_empty() {
                    ls
                } else {
                    return None;
                }
            }
            Err(why) => return Some(Err(why)),
        };
        match app_code::sources(&self.app) {
            Ok(sources) if sources == installed.sources => {}
            Ok(_) => return None,
            Err(why) => return Some(Err(why)),
        }
        match direct_fingerprint(&self.app, exact_library_build::Host::Android) {
            Ok(direct) if direct == installed.direct => {}
            Ok(_) => return None,
            Err(why) => return Some(Err(why)),
        }
        let work = self.work(&device);
        let code = work.join("app-code");
        let file = langs
            .iter()
            .map(|l| l.file_name())
            .collect::<Vec<_>>()
            .join(", ");
        let package = installed.package.clone();
        let minimum = installed.minimum;

        let (artifact, ext) = if langs == [app_code::Language::Kotlin] {
            let app = self.app.clone();
            let compiled =
                contract::app_code_plans(&app, None, Some("android")).and_then(|plans| {
                    self.ensure_kotlin_compiler(&code).and_then(|worker| {
                        worker.compile_dex(&app, &plans, minimum, &work.join("kotlin-dex"))
                    })
                });
            match compiled {
                Ok((dex, files)) => {
                    self.code_files = files;
                    (dex, "dex")
                }
                Err(why) => return Some(Err(why)),
            }
        } else {
            let library = work.join("libexact_app_code.so");
            let built = resolve_android_root(&self.app).and_then(|root| {
                app_code::build_with_root(
                    &self.app,
                    &root,
                    &code,
                    device.target(),
                    minimum,
                    false,
                    &library,
                )
            });
            match built {
                Ok(files) => {
                    self.code_files = files;
                    (library, "so")
                }
                Err(why) => return Some(Err(why)),
            }
        };
        if inputs.superseded() {
            return Some(Ok(()));
        }
        self.generation += 1;
        let name = format!("{}-{}.{ext}", std::process::id(), self.generation);
        let sent = device.send(&package, &artifact, &name, &file);
        if sent.is_ok() {
            eprintln!("exact dev (Android): reloaded {file} on {}", device.serial);
        }
        Some(sent)
    }

    /// `saved` is there when the app is already open.
    fn install(&mut self, saved: Option<&mut InputWatch>) -> Result<(), Refusals> {
        let again = saved.is_some();
        let Some(device) = self.device.clone() else {
            return Ok(());
        };
        // Without a full success below, the next build is a whole one.
        let installed = self.installed.take();
        let work = self.work(&device);
        let apk = self.build(device.abi, &work)?;
        if saved.is_some_and(InputWatch::superseded) {
            self.installed = installed;
            return Ok(());
        }
        let settings = exact_android_tool::hybrid_settings(&self.app, false).map_err(refusal)?;
        let package = settings.split(':').nth(1).unwrap_or_default();
        let package = package.replace('-', "_");
        device
            .run(
                &["install", "-r", &apk.to_string_lossy()],
                "install the app",
            )
            .and_then(|_| device.start(&package, again))
            .map_err(refusal)?;
        self.generation += 1;
        eprintln!(
            "exact dev (Android): running {package} on {}",
            device.serial
        );
        let found =
            app_code::detect_all_for(&self.app, app_code::Host::Android).map_err(refusal)?;
        if !found.is_empty() {
            let languages: Vec<_> = found.into_iter().map(|(l, _)| l).collect();
            let has_kotlin = languages.contains(&app_code::Language::Kotlin);
            if !has_kotlin {
                self.kotlin_compiler = None;
            }
            let manifest = Manifest::read(&self.app).map_err(refusal)?;
            let minimum = exact_android_tool::minimum_sdk(&manifest.json, manifest.draws_in_rust())
                .map_err(refusal)?;
            let code_work = work.join("app-code");
            self.code_files = app_code::files(&self.app, &code_work, device.target());
            if has_kotlin {
                let app = self.app.clone();
                if let Ok(plans) = contract::app_code_plans(&app, None, Some("android")) {
                    if let Ok(worker) = self.ensure_kotlin_compiler(&code_work) {
                        // Warm the JIT once so the first edit stays well under 2 s.
                        let _ = worker.compile_dex(
                            &app,
                            &plans,
                            minimum,
                            &work.join("kotlin-dex-warm"),
                        );
                    }
                }
            }
            self.installed = Some(Installed {
                package,
                minimum,
                languages,
                sources: app_code::sources(&self.app).map_err(refusal)?,
                direct: direct_fingerprint(&self.app, exact_library_build::Host::Android)
                    .map_err(refusal)?,
            });
        } else {
            self.kotlin_compiler = None;
        }
        Ok(())
    }

    /// The builder is a shell script.
    #[cfg(windows)]
    fn build(&self, _: &str, _: &Path) -> Result<PathBuf, Refusals> {
        let why = "`exact dev android` builds on macOS and Linux. On Windows, run `exact build android` and install the APK.";
        Err(refusal(why))
    }

    #[cfg(unix)]
    fn build(&self, abi: &str, work: &Path) -> Result<PathBuf, Refusals> {
        let argv = ["check", "android"].map(String::from);
        let checked = crate::parse::parse(&crate::grammar(), &argv, &self.app)
            .map_or_else(exact_op::Outcome::refused, |(op, req)| (op.handler)(&req));
        if Verdict::of(&checked.findings, false) != Verdict::Pass {
            return Err(checked.findings);
        }
        let builder_root = resolve_android_root(&self.app).map_err(refusal)?;
        eprintln!("exact dev (Android): building the app for {abi}...");
        fs::create_dir_all(work).map_err(|e| refusal(format!("{}: {e}", work.display())))?;
        let apk = work.join("app.apk");
        let exact = std::env::current_exe().map_err(|e| refusal(e.to_string()))?;
        let mut build = Command::new("sh");
        build
            .current_dir(&builder_root)
            .arg("android/hybrid/build.sh")
            .arg(&self.app)
            .arg("--out")
            .arg(&apk)
            .args(["--profile", "host-dev", "--core", "--steps"])
            .args(["--all-features", "--abis", abi])
            .envs(exact_android_tool::builder_java().map_err(refusal)?)
            .env("EXACT_ROOT", &builder_root)
            .env("EXACT_ANDROID_TOOLS", exact)
            .env("EXACT_APP_CODE_WORK", work.join("app-code"))
            .stdout(Stdio::inherit());
        output(build, "build the app").map_err(refusal)?;
        Ok(apk)
    }
}

/// Resolves the Android builder root: the active checkout when running from source, or the
/// installed `android-builder` part (or self-contained root) under `EXACT_TOOLCHAIN_ROOT`.
fn resolve_android_root(app: &Path) -> Result<PathBuf, String> {
    let Some(root) = std::env::var_os("EXACT_TOOLCHAIN_ROOT").map(PathBuf::from) else {
        return Ok(contract::root::checkout());
    };
    if root.join("android/hybrid/build.sh").is_file() {
        return Ok(root);
    }
    let core = exact_toolchain::manifest(&root).map_err(|e| e.to_string())?;
    let usage = exact_toolchain::Use::AndroidBuild;
    let &[name] = exact_toolchain::parts_for(usage) else {
        return Err("Expected a single native builder part.".into());
    };
    if !core.parts.contains_key(name) {
        return Err(format!(
            "This toolchain omits {name}. Select a toolchain release that includes {name}."
        ));
    }
    let mut installed =
        exact_toolchain::install_core_parts(&root, &core, usage, app).map_err(|e| e.to_string())?;
    let dir = installed
        .remove(name)
        .map(|part| part.directory)
        .ok_or_else(|| format!("No installed {name} for this toolchain."))?;
    if !dir.join("android/hybrid/build.sh").is_file() {
        return Err("The Android builder is missing from this toolchain.".into());
    }
    Ok(dir)
}

fn refusal(why: impl Into<String>) -> Refusals {
    vec![refused(why, None)]
}

fn output(mut command: Command, step: &str) -> Result<Output, String> {
    let out = command.output().map_err(|e| format!("{step}: {e}"))?;
    if out.status.success() {
        return Ok(out);
    }
    let (stdout, stderr) = (&out.stdout, &out.stderr);
    let text = [stderr, stdout].map(|bytes| String::from_utf8_lossy(bytes).trim().to_owned());
    Err(format!("{step}: {}", text.join("\n").trim()))
}

impl Device {
    fn target(&self) -> &'static str {
        match self.abi {
            "armeabi-v7a" => "armv7-linux-androideabi",
            _ => "aarch64-linux-android",
        }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut adb = Command::new(&self.adb);
        adb.args(["-s", &self.serial]).args(args);
        adb
    }

    fn run(&self, args: &[&str], step: &str) -> Result<Output, String> {
        output(self.command(args), step)
    }

    /// Writes the library where only the app and the shell of a debuggable app can, under a new
    /// name and read-only, and starts the app again.
    fn send(
        &self,
        package: &str,
        library: &Path,
        name: &str,
        file_label: &str,
    ) -> Result<(), String> {
        let unread = |e: std::io::Error| format!("{}: {e}", library.display());
        let file = fs::File::open(library).map_err(unread)?;
        let size = file.metadata().map_err(unread)?.len();
        // `cat` also succeeds when the connection ends early.
        let write = format!(
            "set -e; mkdir -p code_cache/exact-app-code; cd code_cache/exact-app-code; \
             cat > {name}; [ $(wc -c < {name}) -eq {size} ] || \
             {{ rm -f {name}; echo The device got a part of the library. >&2; exit 1; }}; \
             chmod 400 {name}; echo {name} > next; mv next current; \
             for old in *.so *.dex; do [ \"$old\" = \"{name}\" ] || rm -f \"$old\"; done"
        );
        let mut adb = self.command(&["shell", "-T", "run-as", package, "sh", "-c"]);
        adb.arg(format!("'{write}' && {}", starting(package, true)))
            .stdin(file);
        started(&output(adb, &format!("send {file_label} to the app"))?.stdout)
    }

    fn start(&self, package: &str, again: bool) -> Result<(), String> {
        let out = self.run(&["shell", &starting(package, again)], "start the app")?;
        started(&out.stdout)
    }
}

/// Ends the app and opens it, `again` at the page that it showed.
fn starting(package: &str, again: bool) -> String {
    let extra = if again {
        " --ez exact_keep_page true"
    } else {
        ""
    };
    format!("am start -S -n {package}/exact.android.ExactActivity{extra} 2>&1")
}

/// `am` reports most failures only in its text.
fn started(text: &[u8]) -> Result<(), String> {
    let text = String::from_utf8_lossy(text);
    match text.lines().rfind(|line| line.starts_with("Error")) {
        Some(why) => Err(format!("start the app: {why}")),
        None => Ok(()),
    }
}

/// What the app is built for, in its own order.
fn abis(app: &Path) -> Result<Vec<&'static str>, String> {
    let declared = exact_android_tool::android_abis(&Manifest::read(app)?.json)?;
    let declared = declared.as_deref().unwrap_or("arm64-v8a").split(',');
    let known = |abi| match abi {
        "armeabi-v7a" => "armeabi-v7a",
        _ => "arm64-v8a",
    };
    Ok(declared.map(known).collect())
}

fn find_device(app: &Path) -> Result<Device, String> {
    let sdk = exact_toolchain_api::android_sdk::root();
    let adb = sdk.map(|sdk| sdk.join("platform-tools/adb"));
    let adb = adb
        .filter(|adb| adb.is_file())
        .unwrap_or_else(|| "adb".into());
    let mut list = Command::new(&adb);
    list.arg("devices");
    let list = output(list, "list the Android devices")?;
    let wanted = std::env::var("ANDROID_SERIAL").ok();
    let serial = choose(&String::from_utf8_lossy(&list.stdout), wanted.as_deref())?;
    let mut device = Device {
        adb,
        serial,
        abi: "arm64-v8a",
    };
    let runs = device.run(
        &["shell", "getprop", "ro.product.cpu.abilist"],
        "read the ABIs of the device",
    )?;
    let runs = String::from_utf8_lossy(&runs.stdout).trim().to_owned();
    let built = abis(app)?;
    device.abi = built
        .iter()
        .copied()
        .find(|abi| runs.split(',').any(|name| name == *abi))
        .ok_or_else(|| {
            let built = built.join(", ");
            format!("The device runs {runs}, and the app is built for {built}.")
        })?;
    Ok(device)
}

/// The one device in the text of `adb devices`, or the one that `ANDROID_SERIAL` names.
fn choose(list: &str, wanted: Option<&str>) -> Result<String, String> {
    let rows = list.lines().skip(1).filter_map(|row| row.split_once('\t'));
    let online: Vec<_> = rows
        .filter(|(_, state)| state.trim() == "device")
        .map(|(serial, _)| serial)
        .collect();
    match (wanted.filter(|serial| !serial.is_empty()), &online[..]) {
        (Some(serial), _) if online.contains(&serial) => Ok(serial.to_owned()),
        (Some(serial), _) => Err(format!(
            "The Android device {serial} of ANDROID_SERIAL is not connected."
        )),
        (None, [only]) => Ok((*only).to_owned()),
        (None, []) => Err("Connect an Android device or start an emulator.".into()),
        (None, many) => Err(format!(
            "Set ANDROID_SERIAL to one of the connected Android devices: {}.",
            many.join(", ")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_build_goes_to_the_named_device_or_the_only_one() {
        let one = "List of devices attached\nemulator-5554\tdevice\nR5\tunauthorized\n\n";
        let two = "List of devices attached\nemulator-5554\tdevice\nR5\tdevice\n";
        assert_eq!(choose(one, None).unwrap(), "emulator-5554");
        assert_eq!(choose(two, Some("R5")).unwrap(), "R5");
        assert!(choose(one, Some("R5")).unwrap_err().contains("R5"));
        assert!(choose(two, None).unwrap_err().contains("emulator-5554, R5"));
        assert!(choose("List of devices attached\n", Some("")).is_err());
    }

    #[test]
    fn a_failure_that_am_only_prints_is_an_error() {
        let start = "Stopping: a.b\nStarting: Intent { cmp=a.b/exact.android.ExactActivity }\n";
        assert_eq!(started(start.as_bytes()), Ok(()));
        let missing = format!("{start}Error type 3\nError: Activity class does not exist.\n");
        assert_eq!(
            started(missing.as_bytes()),
            Err("start the app: Error: Activity class does not exist.".into())
        );
    }

    #[test]
    fn the_app_is_built_for_an_abi_of_its_manifest() {
        let app = tempfile::tempdir().unwrap();
        let found = |host: &str| {
            let text = format!(r#"{{"app":{{"id":"dev.exact.x","name":"X"}}{host}}}"#);
            fs::write(app.path().join("app.json"), text).unwrap();
            abis(app.path())
        };
        assert_eq!(found("").unwrap(), ["arm64-v8a"]);
        let old = r#","host":{"android":{"abis":["armeabi-v7a"]}}"#;
        assert_eq!(found(old).unwrap(), ["armeabi-v7a"]);
        assert!(found(&old.replace("armeabi-v7a", "x86")).is_err());
    }
}

#[test]
fn a_save_parses_one_import_in_each_phone_observer() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().canonicalize().unwrap();
    fs::write(
        app.join("app.contract"),
        "component App:\n  resource line = label() as shape string\n  view:\n    text line\n",
    )
    .unwrap();
    fs::write(
        app.join("app.ts"),
        "import { value } from './word'; export function label() { return value; }",
    )
    .unwrap();
    let mut inputs = InputWatch::new(&app);
    let mut ios = super::IosRunner::new(app.clone());
    let mut android = AndroidRunner::new(app.clone());
    for (word, parses) in [("one", 2), ("two", 1), ("two", 0)] {
        fs::write(
            app.join("word.ts"),
            format!("export const value = '{word}';"),
        )
        .unwrap();
        super::ios::observe(&mut inputs, &mut ios);
        android.observe(&mut inputs);
        let counts = [&mut ios.compiler, &mut android.compiler].map(|slot| {
            let session = slot.as_mut().unwrap();
            let stats = session.cache_stats();
            session.reset_cache_stats();
            stats.script_parses
        });
        assert_eq!(counts, [parses; 2]);
    }
}
