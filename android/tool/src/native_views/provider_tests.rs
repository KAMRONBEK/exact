use super::{android_plan, stage_package};

#[test]
fn a_reminder_asks_for_its_permission_beside_a_position() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    std::fs::create_dir(&app).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.both","name":"Both"},"packages":["@exact/location","@exact/notifications"],
"grants":["geolocation","notifications.deliver"],"permissions":{"android.permission.ACCESS_COARSE_LOCATION":"Shows what is near you.",
"android.permission.POST_NOTIFICATIONS":"Tells you about an alarm."},
"host":{"android":{"notificationChannels":[{"id":"quiet","name":"Fire \"A\" $1","importance":"min"},{"id":"other","name":"Other"}]}}}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"use getCurrentPosition, GeolocationResult from "@exact/location"
use scheduleLocal from "@exact/notifications"
component App:
  mutation place as shape GeolocationResult
  action locate:
    send place = getCurrentPosition()
  action remind:
    scheduleLocal(id="a", title="Look", requestPermission=true)
  view:
    column:
      button "Find me" press=locate
      button "Remind" press=remind
"#,
    )
    .unwrap();
    let both = dir.path().join("both");
    stage_package(&app, &both);
    let read = |name: &str| std::fs::read_to_string(both.join(name)).unwrap();
    let manifest = read("AndroidManifest.xml");
    assert!(manifest.contains("android.permission.POST_NOTIFICATIONS"));
    // The provider posts at once and needs no alarm.
    assert!(!manifest.contains("<receiver"), "{manifest}");
    assert!(!manifest.contains("EXACT_ALARM"), "{manifest}");
    let calls = read("calls.kt");
    assert!(calls.contains("reminders.close()"));
    for channel in [
        r#"ReminderChannel("quiet", "Fire \"A\" \$1", 1)"#,
        r#"ReminderChannel("other", "Other", 3)"#,
    ] {
        assert!(calls.contains(channel), "{calls}");
    }
    for prompt in [
        r#""local/@exact/location/getCurrentPosition" -> setOf("android.permission.ACCESS_COARSE_LOCATION")"#,
        r#""local/@exact/notifications/scheduleLocal" -> setOf("android.permission.POST_NOTIFICATIONS")"#,
    ] {
        assert!(calls.contains(prompt), "{calls}");
    }
}

#[test]
fn an_app_that_only_removes_reminders_asks_for_no_permission() {
    let dir = tempfile::tempdir().unwrap();
    let app = &dir.path().join("app");
    std::fs::create_dir(app).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.clear","name":"Clear"},"packages":["@exact/notifications"],"grants":["notifications.deliver"]}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"use cancelLocal from "@exact/notifications"
component App:
  action clear:
    cancelLocal(id="old")
  view:
    button "Clear" press=clear
"#,
    )
    .unwrap();
    let out = dir.path().join("out");
    stage_package(app, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    assert!(!read("AndroidManifest.xml").contains("POST_NOTIFICATIONS"));
    assert!(!read("calls.kt").contains("POST_NOTIFICATIONS"));
    assert!(read("ReminderBindings.kt").contains("cancelLocal"));
}

#[test]
fn push_names_what_is_missing_in_the_firebase_settings() {
    let sample = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/notifications/tests/alarm");
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    for name in ["app.json", "app.contract"] {
        std::fs::copy(sample.join(name), app.join(name)).unwrap();
    }
    let plan = super::android_plan(app);
    let check = || crate::check_manifests(&plan, app, 28);
    let good = std::fs::read_to_string(sample.join("google-services.json")).unwrap();
    let absent = check().unwrap_err();
    assert!(
        absent.contains("google-services.json beside app.json"),
        "{absent}"
    );
    for (from, to, message) in [
        (
            "dev.exact.alarm",
            "dev.exact.else",
            "has no client for dev.exact.alarm",
        ),
        (
            "alarm-key-for-tests",
            "",
            "has no valid google_api_key for dev.exact.alarm",
        ),
        (
            "100000000001\", \"project_id",
            "1<b>\", \"project_id",
            "has no valid gcm_defaultSenderId",
        ),
        (
            "project_info\"",
            "project\"",
            "has no valid gcm_defaultSenderId",
        ),
        ("{", "", "google-services.json: "),
    ] {
        assert!(good.contains(from), "{from}");
        std::fs::write(app.join("google-services.json"), good.replacen(from, to, 1)).unwrap();
        let error = check().unwrap_err();
        assert!(error.contains(message), "{error}");
        assert!(error.contains("dev.exact.alarm"), "{error}");
    }
    let record = |settings: &str| {
        std::fs::write(app.join("google-services.json"), settings).unwrap();
        check().unwrap();
        crate::native_views::push::record(app, &plan)
            .unwrap()
            .unwrap()
    };
    let other = good.replace("alarm-key-for-tests", "alarm-key-changed");
    let default = record(&good);
    assert_ne!(default, record(&other));
    let mut config = crate::hybrid_verify::app_config(app).unwrap();
    for quiet in [false, true] {
        config["quiet_push_when_shown"] = quiet.into();
        std::fs::write(app.join("app.json"), config.to_string()).unwrap();
        assert_eq!(record(&good) != default, quiet);
    }
    let rows = |url: &str| serde_json::json!({"swap": {"url": url}});
    let mut records = vec![default];
    for url in ["https://a.example", "https://b.example"] {
        config["quiet_push_when_shown"] = false.into();
        config["notification_actions"] = rows(url);
        std::fs::write(app.join("app.json"), config.to_string()).unwrap();
        let next = record(&good);
        assert!(!records.contains(&next), "{url}");
        records.push(next);
    }
}

#[test]
fn only_an_app_that_sends_its_live_activity_carries_one() {
    let slots: String = ["compactLeading", "compactTrailing", "minimal"]
        .map(|slot| format!("    view slot=\"{slot}\":\n      text place\n"))
        .concat();
    let regions: String = ["leading", "trailing", "center", "bottom"]
        .map(|slot| format!("      view slot=\"{slot}\":\n        text place\n"))
        .concat();
    let source = |action: &str| {
        format!(
            r#"routes nav:
  home "/":
    order "/orders/:id"
type State = {{ place: string, done: number }}
type Started = {{ id: string }}
component App:
  state pressed = false
  mutation sent as shape Started
  action start:
    {action}
  view:
    main navigationKey=`${{top(nav).id}}`:
      button "Start" press=start
component Card:
  props:
    place: string
    done: number
  view:
    view slot="lockScreen":
      link place href=path("order", place)
{slots}    view slot="expanded":
{regions}"#
        )
    };
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    std::fs::create_dir(&app).unwrap();
    let declare = |progress: &str| {
        let manifest = serde_json::json!({
            "app": {"id": "dev.exact.live", "name": "Live"},
            "host": {"android": {"notificationChannels": [
                {"id": "other", "name": "Other"}, {"id": "ride", "name": "Rides $1", "importance": "high"}]}},
            "live_activities": [
                {"kind": "ride", "title": "Ride", "component": "Card", "state": "State",
                    "preview": {"place": "Here", "done": 0.5},
                    "android": {"channel": "ride", "title": "place", "progress": progress}},
                {"kind": "plain", "component": "Card", "state": "State", "preview": {"place": "Here", "done": 0.5}}]
        });
        std::fs::write(app.join("app.json"), manifest.to_string()).unwrap();
    };
    let write = |action: &str| {
        std::fs::write(app.join("app.contract"), source(action)).unwrap();
        super::android_plan(&app)
    };
    let send = r#"send sent = startActivity("ride", State(place="Here", done=0))"#;
    declare("done");
    let plan = write(send);
    let out = dir.path().join("out");
    super::stage_android_native_views(&plan, &app, &out).unwrap();
    let table = std::fs::read_to_string(out.join("activities/Declared.kt")).unwrap();
    for row in [
        r#"LiveUpdate("ride", "State", LiveChannel("ride", "Rides \$1", 4), "Ride", "place", null, "done", null, null, false, listOf("/orders/" to false, "place" to true))"#,
        r#"LiveUpdate("plain", "State", LiveChannel("exact.activity.plain", null, 2), null, null, null, null, null, null, false, listOf("/orders/" to false, "place" to true))"#,
        "Int = android.R.drawable.ic_popup_reminder",
    ] {
        assert!(table.contains(row), "{row}: {table}");
    }
    let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    for permission in crate::native_views::activities::PERMISSIONS {
        assert_eq!(manifest.matches(permission).count(), 1, "{manifest}");
    }
    // A tap reaches the running app without a launcher of its own, so windows need no other activity.
    let window = write("openWindow(\"/\", reuse=false)\n    send sent = startActivity(\"ride\", State(place=\"Here\", done=0))");
    assert!(exact_core_link::plan_opens_android_windows(&window));
    assert!(!crate::native_views::protocol::validate(&window, &Default::default(), &[]).unwrap());

    // The Windows builder links no generated host code.
    assert!(crate::native_views::stage_or_check(&plan, &app, None, None, false).is_err());

    declare("place");
    let refused = dir.path().join("refused");
    let error = super::stage_android_native_views(&plan, &app, &refused).unwrap_err();
    assert!(
        error.contains("`android.progress` takes a number from 0 to 1"),
        "{error}"
    );
    assert!(!refused.exists());

    // An app that declares an activity and never sends it stages nothing.
    let quiet = write("pressed = true");
    super::stage_android_native_views(&quiet, &app, &refused).unwrap();
    assert!(!refused.exists());
}

#[test]
fn an_app_with_push_opens_a_window_beside_its_launcher() {
    let sample = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/notifications/tests/alarm");
    let dir = tempfile::tempdir().unwrap();
    std::fs::copy(sample.join("app.json"), dir.path().join("app.json")).unwrap();
    let source = std::fs::read_to_string(sample.join("app.contract")).unwrap();
    let window = r#"      link "Open" href="/alarms/1" target="_blank"
      text token"#;
    for (calls, opens) in [
        (source.clone(), false),
        (source.replacen("      text token", window, 1), true),
    ] {
        std::fs::write(dir.path().join("app.contract"), calls).unwrap();
        let plan = super::android_plan(dir.path());
        let document = crate::native_views::protocol::validate(&plan, &Default::default(), &[]);
        assert_eq!(document.unwrap(), opens);
    }
}

#[test]
fn a_meter_and_network_changes_share_one_module_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let app = &dir.path().join("app");
    std::fs::create_dir(app).unwrap();
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.both","name":"Both"},"packages":["@exact/device","@exact/media"],
"grants":["media.microphone"],"permissions":{"android.permission.RECORD_AUDIO":"Shows the level.",
"android.permission.ACCESS_NETWORK_STATE":"Shows the network."}}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"use audioLevel from "@exact/media"
use networkChanges, NetworkState from "@exact/device"
component App:
  resource level = audioLevel() as shape number
  resource link = networkChanges() as shape NetworkState
  view:
    text `${level} ${link.connection}`
"#,
    )
    .unwrap();
    let out = dir.path().join("out");
    stage_package(app, &out);
    let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    let offline = dir.path().join("offline");
    let refusal =
        crate::native_views::stage_or_check(&android_plan(app), app, Some(&offline), None, true)
            .unwrap_err();
    assert!(
        refusal.contains("ACCESS_NETWORK_STATE") && refusal.contains("--offline"),
        "{refusal}"
    );
    assert!(!offline.exists());
    for permission in ["ACCESS_NETWORK_STATE", "RECORD_AUDIO"] {
        assert!(manifest.contains(permission), "{manifest}");
    }
    let copies = std::fs::read_dir(&out)
        .unwrap()
        .filter_map(|file| std::fs::read_to_string(file.unwrap().path()).ok())
        .filter(|text| text.contains("enum class CallOrigin"))
        .count();
    assert_eq!(copies, 1);
    let calls = std::fs::read_to_string(out.join("calls.kt")).unwrap();
    assert!(calls.contains("override fun close() { device.close(); recorder.close() }"));
}

#[test]
fn an_app_links_only_the_part_of_the_device_that_it_reads() {
    let exits = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/device/tests/exits");
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("exits");
    // The app explains no permission, which the calls of the network need.
    assert!(!crate::command::shares_streams(&android_plan(&exits)));
    stage_package(&exits, &out);
    assert!(out.join("ExitReasons.kt").exists());
    for unused in ["ExactDevice.kt", "DeviceProvider.kt", "ModuleRuntime.kt"] {
        assert!(!out.join(unused).exists(), "{unused}");
    }

    let network = exits.with_file_name("reconnect");
    let out = dir.path().join("network");
    assert!(crate::command::shares_streams(&android_plan(&network)));
    stage_package(&network, &out);
    assert!(!out.join("ExitReasons.kt").exists());

    let both = dir.path().join("both-app");
    std::fs::create_dir(&both).unwrap();
    std::fs::copy(network.join("app.json"), both.join("app.json")).unwrap();
    std::fs::write(
        both.join("app.contract"),
        r#"use exitReasons, networkChanges, ExitReason, NetworkState from "@exact/device"
component App:
  resource exits = exitReasons() as shape ExitReason[] else empty()
  resource link = networkChanges() as shape NetworkState
  view:
    text `${exits.length} ${link.connection}`
"#,
    )
    .unwrap();
    let out = dir.path().join("both");
    assert!(crate::command::shares_streams(&android_plan(&both)));
    stage_package(&both, &out);
    let calls = std::fs::read_to_string(out.join("calls.kt")).unwrap();
    assert!(calls
        .contains(r#"if (operation == "exitReasons") exact.modules.exact_device.invokeExact("#));
    assert!(calls.contains("else device.invokeExact("));
}

#[test]
fn an_app_that_offers_a_widget_links_only_that_call() {
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/device/tests/pin");
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("pin");
    stage_package(&app, &out);
    assert!(out.join("PinWidget.kt").exists());
    for unused in ["ExitReasons.kt", "ExactDevice.kt", "DeviceProvider.kt"] {
        assert!(!out.join(unused).exists(), "{unused}");
    }
    // The host runs it only for a press in the foreground.
    let press = r#""local/@exact/device/requestPinWidget" -> setOf<String>()"#;
    let calls = std::fs::read_to_string(out.join("calls.kt")).unwrap();
    assert!(calls.contains(press), "{calls}");
}

#[test]
fn a_plan_that_sends_a_read_is_refused() {
    let exits = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/device/tests/exits");
    let mut plan = android_plan(&exits);
    let dir = tempfile::tempdir().unwrap();
    plan.modules[0].send = true;
    let out = dir.path().join("exits");
    let refusal = crate::stage_android_native_views(&plan, &exits, &out).unwrap_err();
    assert!(refusal.contains("Recompile"), "{refusal}");
}

#[test]
fn an_app_links_only_the_clipboard_calls_that_it_makes() {
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/clipboard/tests/paste");
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("paste");
    stage_package(&app, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    assert!(read("ReadText.kt").contains("ClipboardManager"));
    // The host runs a presentation only for a press in the foreground.
    let press = r#""local/@exact/clipboard/readText" -> setOf<String>()"#;
    assert!(read("calls.kt").contains(press));
    assert!(!read("calls.kt").contains("writeText"));
    assert!(!out.join("ReadImage.kt").exists());
    let pictures = dir.path().join("paste-picture");
    stage_package(&app.with_file_name("paste-picture"), &pictures);
    let calls = std::fs::read_to_string(pictures.join("calls.kt")).unwrap();
    assert!(calls.contains(&press.replace("readText", "readImage")));
    for file in ["ReadImage.kt", "Picture.kt", "ClipboardFiles.kt"] {
        assert!(pictures.join(file).is_file(), "{file}");
    }
    for file in [
        "WritePng.kt",
        "Sanitizer.kt",
        "WriteImage.kt",
        "ReadText.kt",
    ] {
        assert!(!pictures.join(file).exists(), "{file}");
    }
    let manifest = std::fs::read_to_string(pictures.join("AndroidManifest.xml")).unwrap();
    assert!(!manifest.contains("ClipboardPictures"));
    for writes in [
        "Write.kt",
        "WriteOptions.kt",
        "WriteClip.kt",
        "WriteHtml.kt",
        "Sanitizer.kt",
    ] {
        assert!(!out.join(writes).exists(), "{writes}");
    }

    let writer = dir.path().join("writer");
    std::fs::create_dir(&writer).unwrap();
    std::fs::copy(app.join("app.json"), writer.join("app.json")).unwrap();
    let entry = |options: &str| {
        let text = format!(
            r#"use writeText from "@exact/clipboard"
component App:
  action copy:
    writeText(text="one"{options})
  view:
    button "Copy" press=copy
"#
        );
        std::fs::write(writer.join("app.contract"), text).unwrap();
        android_plan(&writer)
    };
    for options in ["", ", localOnly=true"] {
        let plan = entry(options);
        assert!(exact_core_plan::clipboard_writer_required(&plan));
        assert!(exact_module_schema::local::provider_ids(&plan)
            .next()
            .is_none());
    }

    entry(", sensitive=true, localOnly=true");
    let out = dir.path().join("sensitive");
    stage_package(&writer, &out);
    assert!(out.join("Write.kt").exists() && out.join("WriteClip.kt").exists());
    for unused in [
        "WriteUrl.kt",
        "ClipboardKinds.kt",
        "ReadText.kt",
        "WriteHtml.kt",
        "WriteImage.kt",
        "ClipboardFiles.kt",
        "Sanitizer.kt",
    ] {
        assert!(!out.join(unused).exists(), "{unused}");
    }
    let calls = std::fs::read_to_string(out.join("bindings_0.kt")).unwrap();
    assert!(calls.contains("`writeText`(") && !calls.contains("`writeHtml`("));
}

#[test]
fn choosing_a_photo_needs_no_library_permission() {
    let dir = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/photos/tests/choose");
    let out = dir.path().join("picked");
    stage_package(&app, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    let manifest = read("AndroidManifest.xml");
    assert!(!manifest.contains("READ_MEDIA_"), "{manifest}");
    assert!(!manifest.contains("EXTERNAL_STORAGE"), "{manifest}");
    let calls = read("calls.kt");
    let pick = r#""local/@exact/photos/pickMedia" -> setOf<String>()"#;
    assert!(calls.contains(pick), "{calls}");
    assert!(!calls.contains("queryLibrary"), "{calls}");
    let bindings = read("bindings_0.kt");
    assert!(bindings.contains("PhotoAsset"), "{bindings}");
    for unused in ["LibraryPhoto", "PhotoLibrary"] {
        assert!(!bindings.contains(unused), "{bindings}");
    }
    assert!(manifest.contains("android.provider.action.PICK_IMAGES"));
    assert!(manifest.contains("android.intent.action.PICK"));
    assert!(out.join("Picker.kt").is_file());
    assert!(out.join("PhotoSelection.kt").is_file());
}

#[test]
fn finding_a_photo_asks_for_images_and_links_no_picker() {
    let dir = tempfile::tempdir().unwrap();
    let app = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../modules/packages/photos/tests/find");
    let out = dir.path().join("found");
    stage_package(&app, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    let manifest = read("AndroidManifest.xml");
    for permission in [
        r#"android.permission.READ_MEDIA_IMAGES" />"#,
        r#"android.permission.READ_MEDIA_VISUAL_USER_SELECTED" />"#,
        r#"android.permission.READ_EXTERNAL_STORAGE" android:maxSdkVersion="32" />"#,
    ] {
        assert!(manifest.contains(permission), "{permission}\n{manifest}");
    }
    assert!(!manifest.contains("PICK_IMAGES") && !manifest.contains("READ_MEDIA_VIDEO"));
    assert!(out.join("Library.kt").is_file() && !out.join("Picker.kt").exists());
    let calls = read("calls.kt");
    let asks = r#""local/@exact/photos/queryLibrary" -> setOf("android.permission.READ_MEDIA_IMAGES", "android.permission.READ_EXTERNAL_STORAGE")"#;
    assert!(calls.contains(asks), "{calls}");
    let bindings = read("bindings_0.kt");
    assert!(bindings.contains("`openPhoto`(") && !bindings.contains("`pickMedia`("));

    let copy = dir.path().join("unexplained");
    std::fs::create_dir(&copy).unwrap();
    let config = std::fs::read_to_string(app.join("app.json")).unwrap();
    let config = config.replace("Finds the photo you took with a reading.", " ");
    std::fs::write(copy.join("app.json"), config).unwrap();
    let plan = android_plan(&app);
    let error =
        crate::stage_android_native_views(&plan, &copy, &dir.path().join("bad")).unwrap_err();
    assert!(
        error.contains("Explain android.permission.READ_MEDIA_IMAGES"),
        "{error}"
    );
}

#[test]
fn a_contact_pick_adds_no_permission() {
    let packages = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../modules/packages");
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("invite");
    stage_package(&packages.join("contacts/tests/invite"), &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    let manifest = read("AndroidManifest.xml");
    assert!(!manifest.contains("CONTACTS"), "{manifest}");
    let calls = read("calls.kt");
    let pick = r#""local/@exact/contacts/selectContacts" -> setOf<String>()"#;
    assert!(calls.contains(pick), "{calls}");
}

#[test]
fn the_level_of_a_sound_adds_no_permission_and_goes_beside_a_recorder() {
    use exact_module_schema::local::media::PACKAGE_ID;
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, manifest: &str, body: &str| {
        let app = dir.path().join(name);
        std::fs::create_dir(&app).unwrap();
        std::fs::write(app.join("app.json"), format!(
            r#"{{"app":{{"id":"dev.exact.{name}","name":"Note"}},"packages":["{PACKAGE_ID}"]{manifest}}}"#
        ))
        .unwrap();
        std::fs::write(
            app.join("app.contract"),
            body.replace("PACKAGE", PACKAGE_ID),
        )
        .unwrap();
        app
    };
    let play = |id: &str| {
        format!(
            r#"use playbackLevel from "PACKAGE"
component App:
  resource level = playbackLevel(id="{id}") as shape number
  view:
    column:
      audio "assets/note.mp3" id="note"
      text `${{level}}`
"#
        )
    };
    let app = write("play", "", &play("note"));
    let out = dir.path().join("play-out");
    stage_package(&app, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    assert!(!read("AndroidManifest.xml")
        .contains("uses-permission android:name=\"android.permission.RECORD_AUDIO"));
    assert!(read("PlaybackBindings.kt")
        .contains("exact.modules.exact_media.`playbackLevel`(context, a0)"));
    assert!(read("calls.kt").contains("-> exact.modules.exact_media.invokeExact("));
    assert!(!out.join("RecordingProvider.kt").exists());

    let other = android_plan(&write("other", "", &play("song")));
    let error = super::super::check_manifests(&other, &dir.path().join("other"), 26).unwrap_err();
    assert!(error.contains("playbackLevel needs a sound."), "{error}");

    let voice = write(
        "voice",
        r#","grants":["media.microphone"],"permissions":{"android.permission.RECORD_AUDIO":"Records a note."}"#,
        &play("note")
            .replace(
                "use playbackLevel",
                "use playbackLevel, startAudioRecording",
            )
            .replace(
                "  view:\n",
                "  action record:\n    startAudioRecording()\n  view:\n",
            )
            .replace(
                "      text",
                "      button \"Record\" press=record\n      text",
            ),
    );
    let out = dir.path().join("voice-out");
    stage_package(&voice, &out);
    let read = |name: &str| std::fs::read_to_string(out.join(name)).unwrap();
    // Both files are in one package, which the recorder's file gives its types.
    assert!(read("ExactMedia_types.kt").contains("class RecordingOutput("));
    assert!(!read("PlaybackBindings.kt").contains("class "));
    let calls = read("calls.kt");
    assert!(
        calls.contains(
            r#"if (operation == "playbackLevel") exact.modules.exact_media.invokeExact("#
        ),
        "{calls}"
    );
    assert!(calls.contains("else recorder.invokeExact("), "{calls}");
    assert!(!out.join("RecordingLevel.kt").exists());
}

#[test]
fn only_an_app_that_hears_the_microphone_asks_to_record() {
    let dir = tempfile::tempdir().unwrap();
    let stage = |name: &str, provider: &str, manifest: &str, body: &str| {
        let app = dir.path().join(name);
        let module = app.join("modules").join(provider);
        for (file, text) in exact_module_schema::local::install::files(provider).unwrap() {
            let file = module.join(file);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        let head = r#"{"app":{"id":"dev.exact.hear","name":"Hear"}"#;
        std::fs::write(app.join("app.json"), format!("{head}{manifest}}}")).unwrap();
        std::fs::write(app.join("app.contract"), body).unwrap();
        let out = dir.path().join(format!("{name}-out"));
        stage_package(&app, &out);
        out
    };
    let hears = stage(
        "hears",
        "microphone",
        r#","packages":["local/microphone"],"grants":["media.microphone"],"android":{"permissions":["android.permission.RECORD_AUDIO"]}"#,
        r#"use openMicrophone from "local/microphone"
component App:
  mutation access as shape string
  action listen:
    send access = openMicrophone(echoCancellation=false)
  view:
    button "Listen" press=listen
"#,
    );
    let read = |name: &str| std::fs::read_to_string(hears.join(name)).unwrap();
    let manifest = read("AndroidManifest.xml");
    assert!(
        manifest.contains("android.permission.RECORD_AUDIO"),
        "{manifest}"
    );
    let calls = read("calls.kt");
    let prompt =
        r#""local/microphone/openMicrophone" -> setOf<String>("android.permission.RECORD_AUDIO")"#;
    assert!(calls.contains(prompt), "{calls}");

    let commands = stage(
        "commands",
        "speech",
        r#","packages":["local/speech"],"grants":["media.microphone","speech.recognize"],"android":{"permissions":["android.permission.RECORD_AUDIO"]}"#,
        include_str!("../../../../modules/schema/src/local/install/speech/commands.contract"),
    );
    let manifest = std::fs::read_to_string(commands.join("AndroidManifest.xml")).unwrap();
    assert_eq!(
        manifest
            .matches("android.speech.RecognitionService")
            .count(),
        1
    );
    assert!(manifest.contains("android.permission.RECORD_AUDIO"));
    assert!(!manifest.contains("TTS_SERVICE"));

    let silent = stage(
        "silent",
        "microphone",
        "",
        "component App:\n  view:\n    text \"Hi\"\n",
    );
    for entry in std::fs::read_dir(silent).into_iter().flatten() {
        let text = std::fs::read_to_string(entry.unwrap().path()).unwrap_or_default();
        assert!(
            !text.contains("RECORD_AUDIO")
                && !text.contains("microphone")
                && !text.contains("RecognitionService"),
            "{text}"
        );
    }
}

/// The class that the builder writes is the one that LaunchTest.kt runs.
#[test]
fn a_module_starts_with_the_app_only_when_both_ask_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let app = &dir.path().join("app");
    let write = |path: &str, text: &str| {
        let path = app.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    let grant = |grants: &str| {
        write(
            "app.json",
            &format!(
                r#"{{"app":{{"id":"dev.exact.crash","name":"Crash"}},"packages":["local/reporter","local/quiet"],"link":["local/reporter","local/quiet"],"grants":[{grants}]}}"#
            ),
        );
    };
    write("app.contract", "component App:\n  view:\n    text \"Hi\"\n");
    for (slug, requires) in [("reporter", "  requires app.launch\n"), ("quiet", "")] {
        write(
            &format!("modules/{slug}/module.contract"),
            &format!("module:\n{requires}  async read() -> string\n"),
        );
        write(
            &format!("modules/{slug}/android/Read.kt"),
            &format!("package exact.local.{slug}\n"),
        );
    }
    grant("\"app.launch\"");
    let plan = super::android_plan(app);
    let refused = |name: &str, reason: &str| {
        let out = dir.path().join(name);
        for error in [
            crate::check_manifests(&plan, app, 29).unwrap_err(),
            crate::stage_android_native_views(&plan, app, &out).unwrap_err(),
        ] {
            assert!(error.contains(reason), "{error}");
        }
        assert!(!out.exists());
    };
    grant("");
    refused("ungranted", "Add app.launch to app.json grants");
    grant("\"app.launch\"");
    crate::check_manifests(&plan, app, 29).unwrap();
    let out = dir.path().join("granted");
    crate::stage_android_native_views(&plan, app, &out).unwrap();
    assert_eq!(
        std::fs::read_to_string(out.join("launch.kt")).unwrap(),
        include_str!("../../../hybrid/tests/material/GeneratedLaunch.kt")
    );

    write(
        "modules/reporter/module.contract",
        "module:\n  async read() -> string\n",
    );
    let out = dir.path().join("neither");
    crate::stage_android_native_views(&plan, app, &out).unwrap();
    assert!(!out.join("launch.kt").exists());

    write(
        "modules/reporter/module.contract",
        "module:\n  requires app.launch\n  async read() -> string\n",
    );
    std::fs::remove_dir_all(app.join("modules/reporter/android")).unwrap();
    refused("missing", "needs a android implementation");
}

#[test]
fn installed_camera_stages_a_shutter_without_a_microphone() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    for (file, text) in exact_module_schema::local::install::files("camera").unwrap() {
        let file = app.join("modules/camera").join(file);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.lens","name":"Lens"},"packages":["local/camera"],
"grants":["media.camera"],"android":{"permissions":["android.permission.CAMERA"]}}"#,
    )
    .unwrap();
    std::fs::write(
        app.join("app.contract"),
        r#"use { requestCamera, camera-preview } from "local/camera"
component App:
  mutation allowed as shape bool
  state phase = "starting"
  action open:
    send allowed = requestCamera()
  action update(value: string):
    phase = value
  action shoot:
    camera-preview.shutter(target="finder")
  action again:
    camera-preview.retake(target="finder")
  view:
    column:
      if allowed ?? false:
        camera-preview(id="finder", front=true, phase=update, width=240, height=320)
        button "Shoot" press=shoot disabled=(phase != "live")
        button "Retake" press=again disabled=(phase != "review")
      else:
        button "Open" press=open
"#,
    )
    .unwrap();
    let out = dir.path().join("out");
    stage_package(&app, &out);
    let read = |file: &str| std::fs::read_to_string(out.join(file)).unwrap();
    let manifest = read("AndroidManifest.xml");
    assert!(manifest.contains("android.permission.CAMERA"), "{manifest}");
    assert!(!manifest.contains("RECORD_AUDIO"), "{manifest}");
    let calls = read("calls.kt");
    let prompt = r#""local/camera/requestCamera" -> setOf<String>("android.permission.CAMERA")"#;
    assert!(calls.contains(prompt), "{calls}");
}

#[test]
#[ignore = "requires the Android SDK, Kotlin and Java 17 or newer"]
fn widgets_and_live_activities_compile_together() {
    use super::tools;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let app = root.join("apps/caltrain");
    let plan = android_plan(&app);
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("out");
    super::stage_android_native_views(&plan, &app, &out).unwrap();
    crate::stage_widgets(&app, &plan, &out.join("widgets")).unwrap();
    let widget = out.join("Widget.kt");
    std::fs::write(
        &widget,
        r#"package exact.android
open class ExactWidget(kind: String, slug: String)
class WidgetConfiguration(kind: String, title: String, parameters: List<WidgetParameter>)
class WidgetParameter(name: String, title: String, rows: List<WidgetRow>, default: String)
class WidgetRow(value: String, title: String)
"#,
    )
    .unwrap();
    let jdk = tools::Jdk::resolve(&["java"]);
    let (kotlinc, stdlib) = tools::kotlin(&jdk);
    let result = kotlinc()
        .args(["-no-stdlib", "-no-reflect", "-cp"])
        .arg(std::env::join_paths([stdlib, tools::android_jar(36, false)]).unwrap())
        .arg("-d")
        .arg(out.join("classes"))
        .arg(root.join("android/hybrid/tests/jvm/live_updates/Host.kt"))
        .arg(root.join("android/hybrid/app/src/main/java/exact/android/activities/LiveUpdate.kt"))
        .arg(widget)
        .arg(out.join("widgets/Declared.kt"))
        .arg(out.join("activities/Declared.kt"))
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        tools::diagnostic(&result.stderr)
    );
}

#[test]
fn reminder_clicks_link_only_for_a_bound_root() {
    let dir = tempfile::tempdir().unwrap();
    let fixtures = std::path::Path::new("../../modules/packages/notifications/tests");
    for (name, listens) in [("clicks", true), ("status", false)] {
        let out = dir.path().join(name);
        let app = fixtures.join(name);
        let plan = android_plan(&app);
        let options = plan
            .types
            .iter()
            .find(|ty| plan.str(ty.name) == "scheduleLocal__options")
            .unwrap();
        assert_eq!(options.fields.len, 10, "the provider reads ten fields");
        super::stage_android_native_views(&plan, &app, &out).unwrap();
        assert_eq!(out.join("reminder-clicks").exists(), listens);
        let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
        assert_eq!(manifest.contains(r#"android:name="exact.android.ReminderTap" android:targetActivity="exact.android.ExactActivity" android:exported="false""#), listens);
    }
}

#[test]
#[ignore = "requires Android SDK, Kotlin and Java"]
fn reminder_clicks_through_generated_calls() {
    super::run_generated_calls(
        "notifications",
        "clicks",
        "exact.android.ReminderClicksTest",
    );
}

#[test]
#[ignore = "requires Android SDK, Kotlin and Java"]
fn compiled_reminders_through_generated_calls() {
    super::run_generated_calls(
        "notifications",
        "compiled",
        "exact.android.CompiledReminderTest",
    );
}

#[test]
fn only_the_private_reminder_alias_belongs_to_the_host() {
    use crate::hybrid_verify::component_tree;
    let alias = r#"      E: application (line=2)
          E: activity-alias (line=3)
            A: http://schemas.android.com/apk/res/android:name(0x01010003)="exact.android.ReminderTap"
            A: http://schemas.android.com/apk/res/android:exported(0x01010010)=false
            A: http://schemas.android.com/apk/res/android:targetActivity(0x01010202)="exact.android.ExactActivity"
"#;
    assert!(component_tree(alias).0.is_none());
    assert_eq!(component_tree(alias).2, 1);
    let metadata = alias
        .split_once("            A: http://schemas.android.com/apk/res/android:exported")
        .unwrap()
        .0
        .replace("activity-alias", "meta-data");
    assert_eq!(component_tree(&metadata).2, 0);
    assert_eq!(component_tree(&alias.repeat(2)).2, 2);
    for changed in [
        alias.replace("false", "true"),
        alias.replace("ExactActivity", "AnotherActivity"),
        alias.replace("ReminderTap", "AnotherAlias"),
        format!("{alias}              E: intent-filter (line=4)\n"),
    ] {
        assert!(component_tree(&changed).0.is_some());
    }
}

#[test]
fn explicit_empty_reminder_actions_use_the_plain_provider() {
    let dir = tempfile::tempdir().unwrap();
    let clicks = std::path::Path::new("../../modules/packages/notifications/tests/clicks");
    std::fs::copy(clicks.join("app.json"), dir.path().join("app.json")).unwrap();
    let source = std::fs::read_to_string(clicks.join("app.contract")).unwrap();
    for value in ["none", "[]"] {
        let app = source.replace("requestPermission=true", &format!("actions={value}"));
        assert_ne!(app, source);
        std::fs::write(dir.path().join("app.contract"), app).unwrap();
        let plan = android_plan(dir.path());
        let options = plan
            .types
            .iter()
            .find(|ty| plan.str(ty.name) == "scheduleLocal__options")
            .unwrap();
        assert_eq!(options.fields.len, 10, "{value}");
    }
}
