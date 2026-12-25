use super::stage_package;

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
