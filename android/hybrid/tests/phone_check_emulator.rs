//! End-to-end Android emulator test driving `app-library/phone-check` through its own UI screen:
//! timers, app life + Android 12+ `begin_background_task` refusal, 80 KiB Keystore secret,
//! `BiometricPrompt` unlock, Keystore P-256 hardware keys (StrongBox/TEE + ECDH), bundled assets +
//! `blocking` + `files::watch`, real SAF `ACTION_OPEN_DOCUMENT` sheet, and headless `JobService`
//! background wake via `adb shell cmd jobscheduler run -f` (`LLP 1279 step 5`).

#[path = "../../../tools/browser/cargo.rs"]
mod cargo;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const PKG: &str = "dev.exact.appcode";
const ACTIVITY: &str = "dev.exact.appcode/exact.android.ExactActivity";
const DUMP_PATH: &str = "/sdcard/exact-phone-check-ui.xml";

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .expect("canonical repo root")
}

fn sdk_root() -> PathBuf {
    for var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(val) = std::env::var(var) {
            let p = PathBuf::from(val);
            if p.is_dir() {
                return p;
            }
        }
    }
    let home = std::env::var_os("HOME").expect("HOME set");
    PathBuf::from(home).join("Library/Android/sdk")
}

fn adb_bin() -> PathBuf {
    let bin = sdk_root().join("platform-tools/adb");
    if bin.is_file() {
        bin
    } else {
        PathBuf::from("adb")
    }
}

fn adb(serial: &str, args: &[&str]) -> (bool, String, String) {
    let out = Command::new(adb_bin())
        .arg("-s")
        .arg(serial)
        .args(args)
        .output()
        .expect("invoke adb");
    (
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

fn pick_free_emulator_port() -> u16 {
    let out = Command::new(adb_bin())
        .arg("devices")
        .output()
        .expect("adb devices");
    let text = String::from_utf8_lossy(&out.stdout);
    let mut port = 5570u16;
    while port <= 5598 {
        let serial = format!("emulator-{port}");
        if !text.contains(&serial) {
            return port;
        }
        port += 2;
    }
    panic!("no free Android emulator port in 5570..=5598:\n{text}");
}

struct OwnedEmulator {
    name: String,
    serial: String,
    avd_ini: PathBuf,
    avd_dir: PathBuf,
    child: Option<Child>,
}

impl OwnedEmulator {
    fn boot_fresh() -> Self {
        Self::named("exact_phone_check")
    }

    fn named(prefix: &str) -> Self {
        let sdk = sdk_root();
        let emu_bin = sdk.join("emulator/emulator");
        assert!(
            emu_bin.is_file(),
            "Android emulator binary missing at {}",
            emu_bin.display()
        );
        let (target, tag, display, play_store) = if sdk
            .join("system-images/android-36.1/google_apis_playstore/arm64-v8a")
            .is_dir()
        {
            ("android-36.1", "google_apis_playstore", "Google Play", true)
        } else {
            ("android-36", "google_apis", "Google APIs", false)
        };
        let sys_rel = format!("system-images/{target}/{tag}/arm64-v8a/");
        assert!(
            sdk.join(&sys_rel).is_dir(),
            "install the Android 36.1 Google Play arm64 image or the Android 36 Google APIs arm64 image at {}",
            sdk.join(&sys_rel).display()
        );

        let home = PathBuf::from(std::env::var_os("HOME").expect("HOME"));
        let avd_root = home.join(".android/avd");
        fs::create_dir_all(&avd_root).expect("create Android AVD directory");
        let name = format!("{prefix}_{}", std::process::id());
        let avd_ini = avd_root.join(format!("{name}.ini"));
        let avd_dir = avd_root.join(format!("{name}.avd"));
        fs::create_dir_all(&avd_dir).expect("create temp AVD dir");

        let ini_body = format!(
            "avd.ini.encoding=UTF-8\npath={}\npath.rel=avd/{name}.avd\ntarget={target}\n",
            avd_dir.display()
        );
        fs::write(&avd_ini, ini_body).expect("write AVD .ini");

        let config_body = format!(
            "AvdId={name}\n\
             PlayStore.enabled={play_store}\n\
             abi.type=arm64-v8a\n\
             avd.ini.displayname={name}\n\
             avd.ini.encoding=UTF-8\n\
             disk.dataPartition.size=2G\n\
             fastboot.forceColdBoot=yes\n\
             fastboot.forceFastBoot=no\n\
             hw.accelerometer=yes\n\
             hw.arc=false\n\
             hw.audioInput=no\n\
             hw.battery=yes\n\
             hw.cpu.arch=arm64\n\
             hw.cpu.ncore=2\n\
             hw.dPad=no\n\
             hw.device.manufacturer=Generic\n\
             hw.device.name=medium_phone\n\
             hw.gps=yes\n\
             hw.gpu.enabled=yes\n\
             hw.gpu.mode=swiftshader_indirect\n\
             hw.initialOrientation=portrait\n\
             hw.keyboard=yes\n\
             hw.lcd.density=420\n\
             hw.lcd.height=2400\n\
             hw.lcd.width=1080\n\
             hw.mainKeys=no\n\
             hw.ramSize=2048\n\
             hw.sdCard=yes\n\
             hw.sensors.fingerprint=yes\n\
             hw.trackBall=no\n\
             image.sysdir.1={sys_rel}\n\
             sdcard.size=256M\n\
             showDeviceFrame=no\n\
             skin.dynamic=yes\n\
             skin.name=1080x2400\n\
             skin.path=1080x2400\n\
             tag.display={display}\n\
             tag.id={tag}\n\
             target={target}\n\
             vm.heapSize=336\n"
        );
        fs::write(avd_dir.join("config.ini"), config_body).expect("write AVD config.ini");

        let port = pick_free_emulator_port();
        let serial = format!("emulator-{port}");
        let child = Command::new(&emu_bin)
            .args([
                "-avd",
                &name,
                "-port",
                &port.to_string(),
                "-no-window",
                "-no-audio",
                "-no-boot-anim",
                "-no-snapshot",
                "-no-snapshot-save",
                "-gpu",
                "swiftshader_indirect",
            ])
            .env("ANDROID_HOME", &sdk)
            .env("ANDROID_SDK_ROOT", &sdk)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("spawn Android emulator");
        eprintln!(
            "created and started Android emulator {name} ({serial}, pid={})",
            child.id()
        );

        let mut owned = Self {
            name,
            serial,
            avd_ini,
            avd_dir,
            child: Some(child),
        };
        owned.wait_boot(Duration::from_secs(480));
        owned
    }

    fn wait_boot(&mut self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(child) = self.child.as_mut() {
                if let Ok(Some(status)) = child.try_wait() {
                    panic!(
                        "Android emulator {} exited prematurely with {status}",
                        self.name
                    );
                }
            }
            let (ok, out, _) = adb(&self.serial, &["shell", "getprop", "sys.boot_completed"]);
            if ok && out.trim() == "1" {
                let (pm_ok, pm_out, _) = adb(&self.serial, &["shell", "pm", "path", "android"]);
                if pm_ok && pm_out.contains("package:") {
                    let _ = adb(
                        &self.serial,
                        &["shell", "input", "keyevent", "KEYCODE_WAKEUP"],
                    );
                    let _ = adb(&self.serial, &["shell", "wm", "dismiss-keyguard"]);
                    let _ = adb(
                        &self.serial,
                        &[
                            "shell",
                            "settings",
                            "put",
                            "global",
                            "window_animation_scale",
                            "0",
                        ],
                    );
                    let _ = adb(
                        &self.serial,
                        &[
                            "shell",
                            "settings",
                            "put",
                            "global",
                            "transition_animation_scale",
                            "0",
                        ],
                    );
                    let _ = adb(
                        &self.serial,
                        &[
                            "shell",
                            "settings",
                            "put",
                            "global",
                            "animator_duration_scale",
                            "0",
                        ],
                    );
                    return;
                }
            }
            thread::sleep(Duration::from_secs(1));
        }
        panic!(
            "timed out waiting for {} ({}) to boot",
            self.name, self.serial
        );
    }
}

impl Drop for OwnedEmulator {
    fn drop(&mut self) {
        let _ = adb(&self.serial, &["emu", "kill"]);
        if let Some(mut child) = self.child.take() {
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                if child.try_wait().ok().flatten().is_some() {
                    break;
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    break;
                }
                thread::sleep(Duration::from_millis(200));
            }
        }
        let _ = fs::remove_file(&self.avd_ini);
        let _ = fs::remove_dir_all(&self.avd_dir);
        eprintln!(
            "stopped and deleted Android emulator {} ({})",
            self.name, self.serial
        );
    }
}

#[derive(Clone, Debug)]
struct AxNode {
    resource_id: String,
    text: String,
    content_desc: String,
    bounds: (i32, i32, i32, i32),
}

impl AxNode {
    fn center(&self) -> (i32, i32) {
        (
            (self.bounds.0 + self.bounds.2) / 2,
            (self.bounds.1 + self.bounds.3) / 2,
        )
    }

    fn has_area(&self) -> bool {
        self.bounds.2 > self.bounds.0 && self.bounds.3 > self.bounds.1
    }
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

fn parse_bounds(raw: &str) -> Option<(i32, i32, i32, i32)> {
    let trimmed = raw.strip_prefix('[')?.strip_suffix(']')?;
    let (a, b) = trimmed.split_once("][")?;
    let (x1, y1) = a.split_once(',')?;
    let (x2, y2) = b.split_once(',')?;
    Some((
        x1.parse().ok()?,
        y1.parse().ok()?,
        x2.parse().ok()?,
        y2.parse().ok()?,
    ))
}

fn parse_uiautomator_nodes(xml: &str) -> Vec<AxNode> {
    let mut nodes = Vec::new();
    let mut cursor = xml;
    while let Some(pos) = cursor.find("<node ") {
        let rest = &cursor[pos + 6..];
        let Some(end) = rest.find('>') else { break };
        let tag = &rest[..end];
        cursor = &rest[end + 1..];

        let mut attrs: BTreeMap<String, String> = BTreeMap::new();
        let bytes = tag.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            while i < bytes.len() && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/') {
                i += 1;
            }
            let key_start = i;
            while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= bytes.len() || bytes[i] != b'=' {
                break;
            }
            let key = &tag[key_start..i];
            i += 1;
            if i >= bytes.len() || bytes[i] != b'"' {
                break;
            }
            i += 1;
            let val_start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            let val = decode_xml_entities(&tag[val_start..i]);
            if i < bytes.len() {
                i += 1;
            }
            attrs.insert(key.to_owned(), val);
        }

        let bounds = attrs
            .get("bounds")
            .and_then(|b| parse_bounds(b))
            .unwrap_or((0, 0, 0, 0));
        nodes.push(AxNode {
            resource_id: attrs.remove("resource-id").unwrap_or_default(),
            text: attrs.remove("text").unwrap_or_default(),
            content_desc: attrs.remove("content-desc").unwrap_or_default(),
            bounds,
        });
    }
    nodes
}

fn dump_tree(serial: &str) -> Vec<AxNode> {
    let (ok, _, _) = adb(serial, &["shell", "uiautomator", "dump", DUMP_PATH]);
    if !ok {
        return Vec::new();
    }
    let (ok, xml, _) = adb(serial, &["shell", "cat", DUMP_PATH]);
    if !ok {
        return Vec::new();
    }
    parse_uiautomator_nodes(&xml)
}

fn find_by_id<'a>(nodes: &'a [AxNode], id: &str) -> Option<&'a AxNode> {
    nodes.iter().find(|n| {
        n.resource_id == id
            || n.resource_id
                .rsplit_once('/')
                .is_some_and(|(_, tail)| tail == id)
    })
}

fn tap(serial: &str, x: i32, y: i32) {
    let (ok, out, err) = adb(
        serial,
        &["shell", "input", "tap", &x.to_string(), &y.to_string()],
    );
    assert!(ok, "tap ({x},{y}) failed: {out} {err}");
}

fn tap_button(serial: &str, id: &str, label_substr: &str) {
    let deadline = Instant::now() + Duration::from_secs(60);
    while Instant::now() < deadline {
        let nodes = dump_tree(serial);
        let found = find_by_id(&nodes, id).or_else(|| {
            nodes
                .iter()
                .find(|n| n.text.contains(label_substr) || n.content_desc.contains(label_substr))
        });
        if let Some(node) = found.filter(|n| n.has_area()) {
            let (x, y) = node.center();
            tap(serial, x, y);
            return;
        }
        if nodes.is_empty() || dismiss_system_anr(serial, &nodes) {
            continue;
        }
        // Both direct wake buttons follow all the numbered probes. Until one is
        // visible, another dump of the same screen is no reason to reverse direction.
        let at_end = ["bg-refresh", "bg-process"]
            .iter()
            .any(|id| find_by_id(&nodes, id).is_some_and(|node| node.has_area()));
        let (from, to) = if at_end {
            ("700", "1700")
        } else {
            ("1700", "700")
        };
        let (ok, _, err) = adb(
            serial,
            &["shell", "input", "swipe", "540", from, "540", to, "250"],
        );
        assert!(ok, "scroll to {id}: {err}");
        thread::sleep(Duration::from_millis(300));
    }
    let last = dump_tree(serial);
    panic!("could not find button `{id}` (`{label_substr}`) on screen:\n{last:#?}");
}

fn dismiss_system_anr(serial: &str, nodes: &[AxNode]) -> bool {
    if let Some(wait_btn) = find_by_id(nodes, "aerr_wait")
        .or_else(|| find_by_id(nodes, "aerr_close"))
        .filter(|n| n.has_area())
    {
        let (x, y) = wait_btn.center();
        tap(serial, x, y);
        return true;
    }
    false
}

fn wait_any_status(serial: &str, expected: &[&str], timeout: Duration) -> (String, String) {
    let deadline = Instant::now() + timeout;
    let mut last = Vec::new();
    while Instant::now() < deadline {
        let nodes = dump_tree(serial);
        if dismiss_system_anr(serial, &nodes) {
            thread::sleep(Duration::from_millis(400));
            continue;
        }
        if let Some(prob) = find_by_id(&nodes, "problem") {
            if !prob.text.trim().is_empty() {
                panic!(
                    "probe failed with problem={:?} (tree={nodes:#?})",
                    prob.text
                );
            }
        }
        if let Some(st) = find_by_id(&nodes, "status") {
            if expected.iter().any(|&want| st.text == want) {
                let detail = find_by_id(&nodes, "detail")
                    .map(|n| n.text.clone())
                    .unwrap_or_default();
                return (st.text.clone(), detail);
            }
        }
        last = nodes;
        thread::sleep(Duration::from_millis(300));
    }
    panic!("timed out waiting for status in {expected:?}:\n{last:#?}");
}

fn wait_status(serial: &str, expected: &str, timeout: Duration) -> String {
    wait_any_status(serial, &[expected], timeout).1
}

fn ensure_unlocked(serial: &str) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while Instant::now() < deadline {
        let nodes = dump_tree(serial);
        if dismiss_system_anr(serial, &nodes) {
            thread::sleep(Duration::from_millis(400));
            continue;
        }
        let on_keyguard = nodes.iter().any(|n| {
            n.resource_id.contains("keyguard")
                || n.content_desc == "Device locked"
                || n.content_desc == "Lock screen"
        });
        if !on_keyguard && !nodes.is_empty() {
            return;
        }
        let has_pin_entry = nodes.iter().any(|n| {
            n.resource_id.contains("pinEntry")
                || n.resource_id.contains("passwordEntry")
                || n.resource_id.contains("key1")
        });
        if has_pin_entry {
            let _ = adb(serial, &["shell", "input", "text", "1234"]);
            let _ = adb(serial, &["shell", "input", "keyevent", "KEYCODE_ENTER"]);
        } else {
            let _ = adb(serial, &["shell", "input", "keyevent", "KEYCODE_WAKEUP"]);
            let _ = adb(
                serial,
                &[
                    "shell", "input", "swipe", "540", "2000", "540", "400", "200",
                ],
            );
        }
        thread::sleep(Duration::from_millis(400));
    }
}

fn copy_dir_without_exact(src: &Path, dst: &Path) {
    fs::create_dir_all(dst).expect("create phone-check temp dir");
    for entry in fs::read_dir(src).expect("read phone-check dir") {
        let entry = entry.expect("dir entry");
        let name = entry.file_name();
        if name == ".exact" || name == "target" {
            continue;
        }
        let from = entry.path();
        let to = dst.join(name);
        if from.is_dir() {
            copy_dir_without_exact(&from, &to);
        } else {
            fs::copy(&from, &to).expect("copy phone-check file");
        }
    }
}

fn ensure_apk(root: &Path) -> PathBuf {
    if let Ok(path) = std::env::var("EXACT_PHONE_CHECK_APK") {
        let p = PathBuf::from(path);
        if p.is_file() {
            return p;
        }
    }
    let apk = root.join("target/phone-check/android/app.apk");
    let out_dir = apk.parent().unwrap();
    fs::create_dir_all(out_dir).expect("create target/phone-check/android");
    let phone_check_copy = tempfile::tempdir().expect("create temp copy for phone-check");
    copy_dir_without_exact(
        &root.join("app-library/phone-check"),
        phone_check_copy.path(),
    );
    build_release(root, phone_check_copy.path(), out_dir);
    apk
}

fn build_release(root: &Path, app: &Path, out_dir: &Path) {
    let exact = std::env::var_os("EXACT_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            cargo::tool(
                root,
                "exact",
                &["--locked", "-p", "exact-cli", "--bin", "exact"],
            )
        });
    let status = Command::new(&exact)
        .current_dir(app)
        .args(["build", "android", "--release", "--out"])
        .arg(out_dir)
        .status()
        .expect("invoke exact build android --release");
    assert!(status.success(), "building release APK failed: {status}");
}

#[test]
#[ignore = "creates and deletes a fresh Android arm64 emulator to drive app-library/phone-check through its UI"]
fn phone_check_runs_every_service_on_android_emulator() {
    let root = repo_root();
    let apk = ensure_apk(&root);
    let emu = OwnedEmulator::boot_fresh();
    let serial = &emu.serial;

    // 1. Install Phone Check APK, set a lockscreen PIN for BiometricPrompt / UserPresence,
    //    and seed a real document in Downloads for the SAF document picker.
    let (ok, out, err) = adb(serial, &["install", "-r", apk.to_str().unwrap()]);
    assert!(ok, "adb install failed: {out}\n{err}");

    let _ = adb(serial, &["shell", "svc", "power", "stayon", "true"]);
    let _ = adb(
        serial,
        &[
            "shell",
            "settings",
            "put",
            "system",
            "screen_off_timeout",
            "1800000",
        ],
    );
    let _ = adb(serial, &["shell", "locksettings", "set-pin", "1234"]);
    ensure_unlocked(serial);
    let _ = adb(serial, &["shell", "mkdir", "-p", "/sdcard/Download"]);
    let pick_tmp = tempfile::NamedTempFile::new().expect("create temp pick file");
    fs::write(pick_tmp.path(), "picked-from-android-emulator\n").expect("write temp pick file");
    let (ok, out, err) = adb(
        serial,
        &[
            "push",
            pick_tmp.path().to_str().unwrap(),
            "/sdcard/Download/hello-pick.txt",
        ],
    );
    assert!(ok, "seed hello-pick.txt failed: {out}\n{err}");
    let _ = adb(
        serial,
        &[
            "shell",
            "am",
            "broadcast",
            "-a",
            "android.intent.action.MEDIA_SCANNER_SCAN_FILE",
            "-d",
            "file:///sdcard/Download/hello-pick.txt",
        ],
    );

    let _ = adb(serial, &["logcat", "-c"]);
    let (ok, out, err) = adb(serial, &["shell", "am", "start", "-W", "-n", ACTIVITY]);
    assert!(ok, "am start failed: {out}\n{err}");
    wait_status(serial, "IDLE", Duration::from_secs(30));

    let mut results = Vec::new();

    // Probe 2: App Life & Finish Task (Android 12+ refusal + real background/foreground cycle)
    tap_button(serial, "life", "2. App Life");
    let life1 = wait_status(serial, "LIFE OK", Duration::from_secs(20));
    assert!(
        life1.contains("E_UNSUPPORTED") || life1.contains("refused"),
        "expected Android 12+ begin_background_task refusal: {life1}"
    );

    // Change the displayed result so the second life check cannot read the first one.
    // Probe 1: Timers & Random
    tap_button(serial, "timers", "1. Timers");
    let timers = wait_status(serial, "TIMERS OK", Duration::from_secs(20));
    eprintln!("ANDROID timers: TIMERS OK | {timers}");
    results.push(format!("timers: TIMERS OK | {timers}"));

    let (ok, _, err) = adb(serial, &["logcat", "-b", "events", "-c"]);
    assert!(ok, "clear activity events: {err}");
    let (ok, _, err) = adb(serial, &["shell", "input", "keyevent", "KEYCODE_HOME"]);
    assert!(ok, "press Home: {err}");
    let deadline = Instant::now() + Duration::from_secs(60);
    loop {
        let (ok, events, err) = adb(
            serial,
            &["logcat", "-b", "events", "-d", "-s", "wm_on_stop_called"],
        );
        assert!(ok, "read activity stops: {err}");
        if events.contains("exact.android.ExactActivity") {
            break;
        }
        assert!(
            Instant::now() < deadline,
            "ExactActivity did not stop: {events}"
        );
        thread::sleep(Duration::from_millis(100));
    }
    // Resume the existing backgrounded ExactActivity (same as tapping its launcher icon) so
    // onStop -> Background and onStart -> Foreground arrive on the same session.
    let (ok, out, err) = adb(
        serial,
        &[
            "shell",
            "am",
            "start",
            "-W",
            "--activity-reorder-to-front",
            "-a",
            "android.intent.action.MAIN",
            "-c",
            "android.intent.category.LAUNCHER",
            "-n",
            ACTIVITY,
        ],
    );
    assert!(ok, "resume ExactActivity: {out}\n{err}");
    tap_button(serial, "life", "2. App Life");
    let life2 = wait_status(serial, "LIFE OK", Duration::from_secs(20));
    let seen = life2.split("seen=[").nth(1).unwrap_or("");
    assert!(
        seen.contains("Background") && seen.contains("Foreground"),
        "expected Background & Foreground in seen=[...]: {life2}"
    );
    eprintln!("ANDROID life: LIFE OK | {life2}");
    results.push(format!("life: LIFE OK | {life2}"));

    // Probe 3: Keystore 80 KiB secret
    tap_button(serial, "secret", "3. Keychain");
    let secret = wait_status(serial, "SECRET OK", Duration::from_secs(20));
    assert!(
        secret.contains("bytes=81920"),
        "unexpected secret: {secret}"
    );
    eprintln!("ANDROID secret: SECRET OK | {secret}");
    results.push(format!("secret: SECRET OK | {secret}"));

    // Probe 4: BiometricPrompt / UserPresence unlock via PIN 1234
    tap_button(serial, "face", "4. Face");
    let auth_deadline = Instant::now() + Duration::from_secs(25);
    let mut unlocked = false;
    while Instant::now() < auth_deadline {
        let nodes = dump_tree(serial);
        if find_by_id(&nodes, "status").is_some_and(|n| n.text == "FACE UNLOCK OK") {
            unlocked = true;
            break;
        }
        if let Some(use_pin) = nodes.iter().find(|n| {
            let t = n.text.to_ascii_lowercase();
            (t.contains("use pin") || t.contains("use password") || t.contains("use pattern"))
                && n.has_area()
        }) {
            let (x, y) = use_pin.center();
            tap(serial, x, y);
            thread::sleep(Duration::from_millis(400));
            continue;
        }
        if nodes.iter().any(|n| {
            n.resource_id.contains("passwordEntry")
                || n.resource_id.contains("pinEntry")
                || n.text.contains("Enter your PIN")
                || n.text.contains("Confirm your")
        }) {
            let _ = adb(serial, &["shell", "input", "text", "1234"]);
            let _ = adb(serial, &["shell", "input", "keyevent", "KEYCODE_ENTER"]);
            thread::sleep(Duration::from_millis(600));
            continue;
        }
        thread::sleep(Duration::from_millis(350));
    }
    if !unlocked {
        let _ = adb(serial, &["shell", "input", "text", "1234"]);
        let _ = adb(serial, &["shell", "input", "keyevent", "KEYCODE_ENTER"]);
    }
    let face = wait_status(serial, "FACE UNLOCK OK", Duration::from_secs(20));
    assert!(
        face.contains("verified-by-owner"),
        "unexpected face: {face}"
    );
    eprintln!("ANDROID face: FACE UNLOCK OK | {face}");
    results.push(format!("face: FACE UNLOCK OK | {face}"));

    // Probe 5: Hardware keys (Keystore StrongBox/TEE P-256 + ECDH)
    tap_button(serial, "enclave", "5. Secure Enclave");
    let keys = wait_status(serial, "HARDWARE KEYS OK", Duration::from_secs(20));
    assert!(keys.contains("ecdh_match=true"), "unexpected keys: {keys}");
    eprintln!("ANDROID enclave: HARDWARE KEYS OK | {keys}");
    results.push(format!("enclave: HARDWARE KEYS OK | {keys}"));

    // Probe 6: Files, Assets, Blocking & Watch
    tap_button(serial, "files", "6. Files");
    let files = wait_status(serial, "FILES OK", Duration::from_secs(20));
    assert!(
        files.contains("asset=exact-phone-check-asset-v1") && files.contains("watch_event=true"),
        "unexpected files: {files}"
    );
    eprintln!("ANDROID files: FILES OK | {files}");
    results.push(format!("files: FILES OK | {files}"));

    // Probe 8: Real SAF ACTION_OPEN_DOCUMENT picker sheet
    tap_button(serial, "picker", "8. Document Picker");
    let pick_deadline = Instant::now() + Duration::from_secs(60);
    let mut picker = None;
    while Instant::now() < pick_deadline {
        let nodes = dump_tree(serial);
        if dismiss_system_anr(serial, &nodes) {
            thread::sleep(Duration::from_millis(400));
            continue;
        }
        if let Some(prob) = find_by_id(&nodes, "problem") {
            if !prob.text.trim().is_empty() {
                panic!("picker probe failed with problem={:?}", prob.text);
            }
        }
        if find_by_id(&nodes, "status").is_some_and(|n| n.text == "PICKER OK") {
            picker = Some(
                find_by_id(&nodes, "detail")
                    .map(|n| n.text.clone())
                    .unwrap_or_default(),
            );
            break;
        }
        if let Some(target) = nodes
            .iter()
            .find(|n| n.text.contains("hello-pick") && n.has_area())
        {
            // Tap the enclosing grid/list card center (avoids tiny text edges in DocumentsUI).
            let card = find_by_id(&nodes, "item_root").filter(|n| n.has_area());
            let (x, y) = card.unwrap_or(target).center();
            tap(serial, x, y);
            thread::sleep(Duration::from_millis(800));
            continue;
        }
        // Navigate into Downloads if DocumentsUI opened on Recent / another root.
        if let Some(dl) = nodes
            .iter()
            .find(|n| (n.text == "Downloads" || n.content_desc == "Downloads") && n.has_area())
        {
            let (x, y) = dl.center();
            tap(serial, x, y);
            thread::sleep(Duration::from_millis(500));
            continue;
        }
        if let Some(drawer) = nodes.iter().find(|n| {
            let d = n.content_desc.to_ascii_lowercase();
            (d.contains("show roots") || d.contains("open navigation drawer")) && n.has_area()
        }) {
            let (x, y) = drawer.center();
            tap(serial, x, y);
            thread::sleep(Duration::from_millis(500));
            continue;
        }
        thread::sleep(Duration::from_millis(400));
    }
    let picker =
        picker.unwrap_or_else(|| wait_status(serial, "PICKER OK", Duration::from_secs(10)));
    assert!(
        picker.contains("picked-from-android-emulator"),
        "unexpected picker: {picker}"
    );
    eprintln!("ANDROID picker: PICKER OK | {picker}");
    results.push(format!("picker: PICKER OK | {picker}"));

    // Probe 7: Background Tasks -> JobScheduler registration -> `cmd jobscheduler run -f` -> BG WOKE OK
    // Note: the 1ms one-shot request may already wake and complete before probe 7 returns, so
    // accept either BG REGISTERED OK or BG WOKE OK initially, then force the periodic jobId too.
    tap_button(
        serial,
        "background",
        "7. Register & Inspect Background Tasks",
    );
    let (bg_status, bg_reg) = wait_any_status(
        serial,
        &["BG REGISTERED OK", "BG WOKE OK"],
        Duration::from_secs(20),
    );
    eprintln!("ANDROID bg-reg: {bg_status} | {bg_reg}");
    results.push(format!("background-register: {bg_status} | {bg_reg}"));

    let (_, logcat, _) = adb(serial, &["logcat", "-d"]);
    let job_id = logcat
        .lines()
        .rev()
        .find(|line| line.contains("ExactBg: registered task=refresh"))
        .and_then(|line| {
            line.split_whitespace()
                .find_map(|tok| tok.strip_prefix("jobId="))
        })
        .map(str::to_owned)
        .unwrap_or_else(|| {
            panic!("missing ExactBg registered jobId in logcat:\n{logcat}");
        });
    eprintln!("Triggering Android JobScheduler periodic jobId={job_id} for {PKG}");
    let (ok, out, err) = adb(
        serial,
        &["shell", "cmd", "jobscheduler", "run", "-f", PKG, &job_id],
    );
    assert!(ok, "cmd jobscheduler run -f failed: {out}\n{err}");

    let expected_done = format!("ExactBg: completed source=bgRefresh jobId={job_id} rc=0");
    let wake_deadline = Instant::now() + Duration::from_secs(25);
    let mut woke = false;
    while Instant::now() < wake_deadline {
        let (_, logs, _) = adb(serial, &["logcat", "-d"]);
        if logs.contains(&expected_done) {
            for line in logs.lines().filter(|l| l.contains("ExactBg:")) {
                eprintln!("ANDROID logcat: {line}");
            }
            woke = true;
            break;
        }
        thread::sleep(Duration::from_millis(300));
    }
    assert!(
        woke,
        "LibraryBackgroundService did not log `{expected_done}`"
    );

    tap_button(
        serial,
        "background",
        "7. Register & Inspect Background Tasks",
    );
    let bg_woke = wait_status(serial, "BG WOKE OK", Duration::from_secs(20));
    assert!(
        bg_woke.contains("refresh@"),
        "unexpected bg wake: {bg_woke}"
    );
    results.push(format!("background-wake: BG WOKE OK | {bg_woke}"));

    eprintln!(
        "=== ANDROID EMULATOR PHONE-CHECK RESULTS ===\n{}",
        results.join("\n")
    );
}

#[test]
#[ignore = "creates and deletes a fresh Android arm64 emulator to tap the down-capture fixture"]
fn three_listeners_hear_the_down_before_the_button() {
    let stage = tempfile::tempdir().unwrap();
    let apk = stage.path().join("cards.apk");
    let root = repo_root();
    assert!(Command::new(root.join("android/hybrid/build.sh"))
        .arg(root.join("apple/tool/tests/gestures/down-capture"))
        .arg("--out")
        .arg(&apk)
        .args(["--profile", "release", "--abis", "arm64-v8a", "--core"])
        .status()
        .unwrap()
        .success());
    let emu = OwnedEmulator::boot_fresh();
    let serial = emu.serial.as_str();
    let _ = adb(serial, &["shell", "svc", "power", "stayon", "true"]);
    let (ok, out, err) = adb(serial, &["install", "-r", apk.to_str().unwrap()]);
    assert!(ok, "install: {out} {err}");
    let (ok, out, err) = adb(
        serial,
        &[
            "shell",
            "am",
            "start",
            "-W",
            "-n",
            "org.exact.downcapture/exact.android.ExactActivity",
        ],
    );
    assert!(ok, "launch: {out} {err}");

    let wait = |id: &str, expected: Option<&str>| {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            let nodes = dump_tree(serial);
            dismiss_system_anr(serial, &nodes);
            if let Some(item) = find_by_id(&nodes, id) {
                if item.has_area() && expected.is_none_or(|s| item.text == s) {
                    return item.clone();
                }
            }
            assert!(
                Instant::now() < deadline,
                "expected {id} {expected:?}, saw {nodes:#?}"
            );
        }
    };
    // The rows have the same height. Some cannot be activated by accessibility.
    let card = wait("card", None);
    let (x, y) = card.center();
    let height = card.bounds.3 - card.bounds.1;
    for (row, expected) in [
        "card M I D P",
        "stop M P",
        "prevent M I D P",
        "off M I D",
        "plain M I",
        "scroll",
        "pass P",
        "blocked",
        "group",
        "move D",
        "inside D",
    ]
    .into_iter()
    .enumerate()
    {
        tap(serial, x, y + row as i32 * height);
        wait("log", Some(expected));
    }
}

#[path = "../../../app-library/fixtures/combined/cases.rs"]
mod combined;
#[path = "../../../app-library/fixtures/combined/pixel.rs"]
mod pixel;
#[path = "../../../app-library/fixtures/combined/updates.rs"]
mod updates;

#[test]
#[ignore = "builds signed-update APKs and a Kotlin collection and runs them on a fresh emulator"]
fn compiled_apps_with_delivery_device_and_collection() {
    let root = repo_root();
    let work = tempfile::tempdir().unwrap();
    let mut apps = Vec::new();
    for (name, ext, expected) in [
        ("collection", "kt", "note:tea"),
        ("delivery", "kt", "kotlin:android:1:10"),
        ("delivery", "swift", "swift:android:1:10"),
        ("actor", "kt", "kotlin:android:1:10"),
        ("actor", "swift", "swift:android:1:10"),
        ("query", "kt", "kotlin:android:1:42"),
        ("query", "swift", "swift:android:1:42"),
    ] {
        let app = work.path().join(ext).join(apps.len().to_string());
        fs::create_dir_all(&app).unwrap();
        let id = if name == "collection" {
            combined::collection(&app, ext);
            "dev.exact.suite.collections"
        } else {
            match name {
                "query" => combined::query(&app, ext),
                "actor" => {
                    combined::score(&app, ext, None);
                    fs::write(app.join("app.ts"), ACTOR).unwrap();
                }
                _ => updates::prepare(&app, ext, "android-arm64"),
            }
            "dev.exact.combined"
        };
        let out = work.path().join(format!("out-{}", apps.len()));
        build_release(&root, &app, &out);
        let apk = out.join("app.apk");
        if name == "delivery" {
            let resources = out.join("unpacked/assets");
            let unpack = Command::new("unzip")
                .arg("-q")
                .arg(&apk)
                .args(["assets/*", "-d"])
                .arg(out.join("unpacked"))
                .status()
                .unwrap();
            assert!(unpack.success());
            updates::check(
                &app,
                ext,
                &resources,
                "app.plan",
                exact_delivery::ANDROID_APP_CODE,
            );
        }
        apps.push((apk, id, expected, name));
    }

    drive_apps(apps);
}

#[test]
#[ignore = "runs an actor beside Rust, C, C++, Zig and Laser S in a release APK"]
fn compiled_apps_share_an_android_actor() {
    let root = repo_root();
    let work = tempfile::tempdir().unwrap();
    let app = work.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.combined","name":"Combined"},
            "dataActor":{"scope":"session-reset","sources":["nextScore"]}}"#,
    )
    .unwrap();
    fs::write(app.join("app.ts"), ACTOR).unwrap();
    let suite = root.join("app-library/suite/resource");
    for ext in ["rs", "c", "cpp", "zig", "lsr"] {
        let file = format!("app.{ext}");
        let source = fs::read_to_string(suite.join(&file)).unwrap();
        fs::write(
            app.join(file),
            source.replace("greet", &format!("greet{ext}")),
        )
        .unwrap();
    }
    fs::write(
        app.join("app.contract"),
        r#"component App:
  state step = 1
  resource score = nextScore(step) as shape number
  resource rs = greetrs("rs") as shape string
  resource c = greetc("c") as shape string
  resource cpp = greetcpp("cpp") as shape string
  resource zig = greetzig("zig") as shape string
  resource lsr = greetlsr("lsr") as shape string
  action bump:
    step = step + 1
  view:
    column padding=24 gap=12:
      text `${rs} ${c} ${cpp} ${zig} ${lsr}:${step}:${score}` testId="status"
      button "Bump" press=bump testId="bump"
"#,
    )
    .unwrap();
    let out = work.path().join("out");
    build_release(&root, &app, &out);
    drive_apps(vec![(
        out.join("app.apk"),
        "dev.exact.combined",
        "hello:rs hello:c hello:cpp hello:zig hello:lsr:1:10",
        "actor",
    )]);
}

// An Android actor can share the screen with compiled sources but cannot import exact:app.
const ACTOR: &str =
    "let total = 0\nexport function nextScore(n: number): number { return total += n * 10 }";

fn drive_apps(apps: Vec<(PathBuf, &str, &str, &str)>) {
    let emu = OwnedEmulator::boot_fresh();
    let serial = &emu.serial;
    for (apk, id, expected, name) in apps {
        let (ok, out, err) = adb(serial, &["install", apk.to_str().unwrap()]);
        assert!(ok, "{out} {err}");
        let activity = format!("{id}/exact.android.ExactActivity");
        let (ok, out, err) = adb(serial, &["shell", "am", "start", "-W", "-n", &activity]);
        assert!(ok, "{out} {err}");
        let mut expected = expected.to_owned();
        let mut pressed = false;
        let deadline = Instant::now() + Duration::from_secs(45);
        loop {
            let nodes = dump_tree(serial);
            if nodes
                .iter()
                .any(|n| n.text == expected || n.content_desc == expected)
            {
                if name == "query" {
                    let (ok, views, err) = adb(serial, &["shell", "dumpsys", "activity", "top"]);
                    assert!(ok, "{err}");
                    let canvas = views.split("ACTIVITY ").any(|section| {
                        section.starts_with(&activity)
                            && section.contains("android.view.TextureView{")
                    });
                    let capture = Command::new(adb_bin())
                        .args(["-s", serial, "exec-out", "screencap", "-p"])
                        .output()
                        .unwrap();
                    assert!(capture.status.success());
                    if !canvas || !pixel::blue_surface(&capture.stdout) {
                        assert!(
                            Instant::now() < deadline,
                            "missing shader in {activity}, TextureView present: {canvas}"
                        );
                        continue;
                    }
                }
                if name == "actor" && !pressed {
                    tap_button(serial, "bump", "Bump");
                    pressed = true;
                    expected = expected.replace(":1:10", ":2:30");
                    continue;
                }
                break;
            }
            assert!(Instant::now() < deadline, "{expected}: {nodes:?}");
            dismiss_system_anr(serial, &nodes);
            thread::sleep(Duration::from_millis(100));
        }
        assert!(adb(serial, &["uninstall", id]).0);
    }
}

#[path = "../../../js/ibex/tests/support/deadlines.rs"]
mod deadlines;

#[test]
#[ignore = "runs the Kotlin HTTP sender in a release APK on a fresh emulator"]
fn actor_deadlines() {
    let app = tempfile::tempdir().unwrap();
    let server = deadlines::install(app.path());
    let port = format!("tcp:{}", server.origin.rsplit_once(':').unwrap().1);
    let out = tempfile::tempdir().unwrap();
    build_release(&repo_root(), app.path(), out.path());
    let emu = OwnedEmulator::named("f3-actor-deadlines-on-devices");
    let serial = &emu.serial;
    let run = |args: &[&str]| {
        let (ok, out, err) = adb(serial, args);
        assert!(ok, "{args:?}: {out} {err}");
    };
    run(&["reverse", &port, &port]);
    run(&["install", out.path().join("app.apk").to_str().unwrap()]);
    run(&[
        "shell",
        "am",
        "start",
        "-W",
        "-n",
        "dev.exact.deadlines/exact.android.ExactActivity",
    ]);
    tap_button(serial, "probe", "Probe");
    let peer = thread::spawn(move || deadlines::serve(server));
    wait_status(serial, "Ready to retire", Duration::from_secs(45));
    tap_button(serial, "retire", "Retire");
    tap_button(serial, "verify", "Verify");
    wait_status(serial, "Retired", Duration::from_secs(20));
    peer.join().unwrap();
}
