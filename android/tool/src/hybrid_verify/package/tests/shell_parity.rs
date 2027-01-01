//! Input, sound and streams on Windows take the sources and the libraries of `build.sh`.
use super::*;

const FIELDS: &str = r#"component App:
  state draft = ""
  state sent = ""
  state turns = 0
  action edit(next: string):
    draft = next
  action send:
    sent = draft
  action turn:
    turns = turns + 1
  view:
    column padding=24 gap=24:
      textarea value=draft input=edit field-sizing="content" aria-label="Note" width=280
      input value=draft input=edit submit=send field-sizing="content" -exact-text-axis="vertical" aria-label="Name" width=280
      text `Sent: ${sent}` testId="sent"
      button "Turn" press=turn rotate="30deg" translate="40px 60px" scale=1.5 testId="turn"
      column scale=1.5 transform-origin="0 0":
        text `Turns: ${turns}` testId="turns"
"#;

const TURNED: &str = r#"component App:
  state turns = 0
  action turn:
    turns = turns + 1
  view:
    column:
      button "Turn" press=turn rotate="30deg"
"#;

const SOUND: &str = r#"sound "assets/tick.wav"
component App:
  action play:
    playSound("assets/tick.wav", group="ticks", gain=0.5)
  action quiet:
    stopSounds(group="ticks")
  view:
    column padding=24 gap=24:
      button "Play" press=play
      button "Quiet" press=quiet
"#;

const STREAM: &str = r#"type Line = { text: string? }
source lines(room: string) -> Line:
  url "https://127.0.0.1:4433/{room}"
  header "Accept" "application/x-ndjson"
component App:
  state room = "one"
  state live = true
  state log = ""
  state rows = ["First"]
  resource line = lines(room) when live as shape Line?
  action record:
    match line:
      case some(l):
        log = log + (l.text ?? "")
        rows = rows.append(l.text ?? "")
      case none:
        log = ""
  action stop:
    live = false
  view:
    column padding=24 gap=24:
      text log testId="log"
      button "Stop" press=stop
      for row in rows key=row:
        text row
"#;

const ROWS: &str = r#","event_streams":{"line":{"on_event":"record"}}"#;

fn socket() -> String {
    STREAM
        .replace("https:", "wss:")
        .replace("  header \"Accept\" \"application/x-ndjson\"\n", "")
}

fn write(app: &Path, source: &str) {
    write_contract(app, source);
    let streams = if source.contains("resource line") {
        ROWS
    } else {
        ""
    };
    let grants = r#","grants":["net.websocket wss://127.0.0.1:4433"]"#;
    fs::write(
        app.join("app.json"),
        format!(r#"{{"app":{{"id":"com.exact.parity","name":"Parity"}}{streams}{grants}}}"#),
    )
    .unwrap();
    fs::create_dir_all(app.join("assets")).unwrap();
    // One sample of 16-bit PCM at 48 kHz.
    let mut tick = b"RIFF\x26\0\0\0WAVEfmt \x10\0\0\0\x01\0\x01\0".to_vec();
    tick.extend(b"\x80\xbb\0\0\0\x77\x01\0\x02\0\x10\0data\x02\0\0\0\0\0");
    fs::write(app.join("assets/tick.wav"), tick).unwrap();
}

fn features(app: &Path, source: &str) -> Features {
    write(app, source);
    let plan = android::compile(app, None, true).unwrap_or_else(|e| panic!("{e}\n{source}"));
    Features::for_app(&plan, app).unwrap()
}

/// The files that `host-sources.sh` picks for a development host with these features alone.
#[cfg(unix)]
fn shell_sources(root: &Path, features: &[&str]) -> std::collections::BTreeSet<PathBuf> {
    let script = include_str!("../../../../../hybrid/host-sources.sh");
    let mut shell = Command::new("/bin/sh");
    shell
        .args(["-euc", &format!("{script}\nprintf '%s\\n' \"$@\"")])
        .envs(["drawn", "profile"].map(|name| (name, "")))
        .env("nv_stage", "/nowhere")
        .env("stage", "/stage")
        .env("root", crate::workspace().unwrap())
        .env("host_dir", root);
    for name in script.split('$').skip(1) {
        let end = name.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
        let name = &name[..end.unwrap_or(name.len())];
        let paths = ["drawn", "profile", "nv_stage", "stage", "root", "host_dir"];
        if !name.is_empty() && !paths.contains(&name) {
            shell.env(name, if features.contains(&name) { "1" } else { "0" });
        }
    }
    let output = shell.output().unwrap();
    assert!(output.status.success(), "{output:?}");
    let files = String::from_utf8(output.stdout).unwrap();
    files.lines().map(PathBuf::from).collect()
}

#[cfg(unix)]
#[test]
fn each_app_has_the_kotlin_of_the_shell_build() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    let socket = socket();
    // `plan-features.sh` answers most variables from the plan. `build.sh` sets these others,
    // and adds the files of the last column after the loop.
    for (source, selected, after) in [
        (FIELDS, &["has_inputs", "has_keyboard"][..], &[][..]),
        (TURNED, &[], &[]),
        (SOUND, &["has_sounds"], &[]),
        (
            STREAM,
            &["has_event_streams"],
            &["streams/SocketStreamStub.kt"],
        ),
        (
            &socket,
            &["has_event_streams"],
            &["streams/SocketStream.kt"],
        ),
    ] {
        let built = features(app, source).kotlin_sources(&root, app).unwrap();
        let built: std::collections::BTreeSet<_> = (built.iter())
            .map(|path| match path.strip_prefix(app) {
                Ok(generated) => Path::new("/stage").join(generated),
                Err(_) => path.clone(),
            })
            .collect();
        let mut selected = selected.to_vec();
        selected.push("development");
        let plan = android::compile(app, None, true).unwrap();
        selected.extend(crate::needs_child_order(&plan).then_some("child_order"));
        let table = include_str!("../../../../../hybrid/plan-features.sh");
        let rows = table
            .split_whitespace()
            .filter_map(|row| row.split_once(":--"));
        selected.extend(rows.filter_map(|(name, query)| {
            exact_core_link::command::answer(&plan, &format!("--{query}"))?.then_some(name)
        }));
        let mut expected = shell_sources(&root, &selected);
        expected.extend(after.iter().map(|file| root.join(file)));
        assert_eq!(built, expected, "{source}");
    }
}

#[test]
fn each_app_links_its_flags_and_exports_alone() {
    let dir = tempfile::tempdir().unwrap();
    let counter = TURNED.replace(" rotate=\"30deg\"", "");
    let features =
        [&counter, FIELDS, SOUND, STREAM, &socket()].map(|source| features(dir.path(), source));
    for (flag, apps) in [
        ("exact_transforms", &[1][..]),
        ("exact_clock", &[2]),
        ("exact_sounds", &[2]),
        ("exact_event_streams", &[3, 4]),
        ("exact_packaged_streams", &[3, 4]),
        ("exact_socket_streams", &[4]),
    ] {
        let flag = format!("--cfg={flag}");
        for (i, features) in features.iter().enumerate() {
            assert_eq!(
                features.link_flags.contains(&&*flag),
                apps.contains(&i),
                "{flag} {i}"
            );
        }
    }
    for (class, apps) in [("SoundNative", &[2][..]), ("StreamNative", &[3, 4])] {
        for (i, features) in features.iter().enumerate() {
            let exported = features.jni_map().contains(class);
            assert_eq!(exported, apps.contains(&i), "{class} {i}");
        }
    }
    for (i, features) in features.iter().enumerate() {
        let modules = features.cargo_features().any(|name| name == "app-modules");
        assert_eq!(modules, i >= 3, "{i}");
    }
}

#[test]
fn a_sound_session_comes_from_the_manifest() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let root = crate::workspace().unwrap().join(android::KOTLIN);
    for (key, session) in [("", "ambient"), ("playback", "playback")] {
        write(app, SOUND);
        if !key.is_empty() {
            let json = format!(
                r#"{{"app":{{"id":"a.b","name":"A"}},"audio_session":"{key}","host":{{"android":{{"fastSound":true}}}}}}"#
            );
            fs::write(app.join("app.json"), json).unwrap();
        }
        let plan = android::compile(app, None, true).unwrap();
        let features = Features::for_app(&plan, app).unwrap();
        features.kotlin_sources(&root, app).unwrap();
        let made = fs::read_to_string(app.join("SoundSession.kt")).unwrap();
        assert!(made.contains(&format!("FAST_SOUND = {}", !key.is_empty())));
        assert!(made.contains(&format!("SOUND_SESSION = \"{session}\"\n")));
    }
}

#[test]
fn a_build_stages_the_clips_and_the_rows_of_the_streams() {
    let dir = tempfile::tempdir().unwrap();
    for (source, clip, rows) in [
        (SOUND, true, None),
        (STREAM, false, Some("line record - - 60000 0 1")),
    ] {
        let app = &dir.path().join(if clip { "sound" } else { "stream" });
        fs::create_dir(app).unwrap();
        write(app, source);
        let (plan, _, drawings) = android::compile_for(app, None, true, false).unwrap();
        let assets = android::stage(app, app, &plan, &drawings)
            .unwrap()
            .join("assets");
        assert_eq!(assets.join("app_assets/tick.wav").is_file(), clip);
        let staged = fs::read_to_string(assets.join("event-streams")).ok();
        assert_eq!(staged.as_deref(), rows);
        // The host opens a stream itself, so no request of it starts before the engine.
        assert!(!assets.join("launch.exls").exists());
    }
}

#[test]
fn a_host_pack_has_no_mixer_and_no_reader() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    write(app, SOUND);
    assert!(android::compile(app, Some(app), true).is_err());
    write(app, STREAM);
    crate::check_contract_app(app).unwrap();
    let error = crate::check_plain_app(app).unwrap_err();
    assert!(error.contains("event_streams"), "{error}");
}

#[test]
fn an_input_sound_or_stream_app_keeps_the_other_refusals() {
    let dir = tempfile::tempdir().unwrap();
    let say = "source say(text: string) -> bool:\n  socket lines\n  body json\ncomponent App:";
    let stop = "  mutation said as shape bool queue\n  action stop:\n    send said = say(\"x\")\n";
    for source in [
        socket()
            .replace("component App:", say)
            .replace("  action stop:\n", stop),
        FIELDS.replace("submit=send", "change=edit"),
        FIELDS.replace(
            "rotate=\"30deg\"",
            "rotate=(turns > 0 ? \"30deg\" : \"0deg\")",
        ),
        SOUND.replace("    stopSounds(group=\"ticks\")", "    blur()"),
    ] {
        write(dir.path(), &source);
        let error = android::compile(dir.path(), None, true).unwrap_err();
        assert!(error.contains("host-pack"), "{error}\n{source}");
    }
    // Only a resource that `event_streams` names has a reader.
    write(dir.path(), STREAM);
    let plan = android::compile(dir.path(), None, true).unwrap();
    assert!(check_resource_plan(None, &plan).is_err());
}

#[test]
fn a_value_that_the_host_cannot_present_stops_the_build_before_staging() {
    let dir = tempfile::tempdir().unwrap();
    for (from, to, name) in [
        (" -exact-text-axis=\"vertical\"", "", "field-sizing"),
        (
            "aria-label=\"Note\"",
            "aria-label=\"Note\" rotate=\"30deg\"",
            "rotate",
        ),
        ("\"30deg\"", "\"x 30deg\"", "rotate"),
        (
            "column scale=1.5",
            "column rotate=\"4deg\"",
            "transform-origin",
        ),
        (
            "column scale=1.5",
            "column translate=\"4px 4px\"",
            "transform-origin",
        ),
    ] {
        let source = FIELDS.replace(from, to);
        assert_ne!(source, FIELDS);
        write(dir.path(), &source);
        let error = android::compile(dir.path(), None, true).err();
        let error = error.unwrap_or_else(|| panic!("admitted\n{source}"));
        assert!(error.contains(&format!("`{name}`")), "{error}\n{source}");
    }
}

#[test]
fn an_export_has_the_mixer_of_the_app() {
    for sound in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("host.so"), "host").unwrap();
        if sound {
            fs::write(dir.path().join(android::SOUND), "mixer").unwrap();
        }
        let dest = dir.path().join("export");
        export_host(dir.path(), &dest).unwrap();
        assert_eq!(fs::read(dest.join("libexact_android.so")).unwrap(), b"host");
        let mixer = fs::read(dest.join("libexact_sound.so")).ok();
        assert_eq!(mixer.as_deref(), sound.then_some(&b"mixer"[..]));
    }
}

fn package_app(source: &str, export: &str) -> Vec<u8> {
    let dir = checkout_build_dir();
    write(dir.path(), source);
    let apk = package_source(dir.path());
    export_apk(&apk, export);
    fs::read(apk).unwrap()
}

/// Each name with its ZIP method, which is 0 for a stored entry.
fn entries(apk: &[u8]) -> HashMap<String, u16> {
    let zip = verify::zip_directory(Cursor::new(apk)).unwrap();
    zip.entries(apk, None, INVALID_ZIP)
        .map(|entry| entry.unwrap())
        .map(|entry| (entry.name.to_owned(), entry.method))
        .collect()
}

#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_fields_from_checkout() {
    let apk = package_app(FIELDS, "EXACT_ANDROID_FIELDS_APK");
    assert!(!entries(&apk).contains_key(sounds::LIB));
}

#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_sound_from_checkout() {
    let entries = entries(&package_app(SOUND, "EXACT_ANDROID_SOUND_APK"));
    // The dynamic loader maps the library from the APK.
    assert_eq!(entries[sounds::LIB], 0);
    assert_eq!(entries["assets/app_assets/tick.wav"], 0);
}

#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_stream_from_checkout() {
    let entries = entries(&package_app(STREAM, "EXACT_ANDROID_STREAM_APK"));
    assert!(entries.contains_key(STREAMS_ASSET));
}

#[test]
#[ignore = "requires Android SDK, JDK, Kotlin, pinned Android Rust target and offline Cargo dependencies"]
fn source_build_packages_socket_from_checkout() {
    let entries = entries(&package_app(&socket(), "EXACT_ANDROID_SOCKET_APK"));
    assert!(entries.contains_key(STREAMS_ASSET));
}
