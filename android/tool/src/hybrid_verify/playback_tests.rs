use super::*;

const PERMISSIONS: &str = r#"      E: uses-permission (line=3)
        A: http://schemas.android.com/apk/res/android:name(0x01010003)="android.permission.FOREGROUND_SERVICE"
      E: uses-permission (line=4)
        A: http://schemas.android.com/apk/res/android:name(0x01010003)="android.permission.FOREGROUND_SERVICE_MEDIA_PLAYBACK"
"#;
const SERVICE: &str = r#"          E: service (line=6)
            A: http://schemas.android.com/apk/res/android:name(0x01010003)="exact.android.PlaybackService"
            A: http://schemas.android.com/apk/res/android:exported(0x01010010)=false
            A: http://schemas.android.com/apk/res/android:stopWithTask(0x0101036a)=true
            A: http://schemas.android.com/apk/res/android:foregroundServiceType(0x01010599)=0x00000002
"#;

fn verify(playback: bool, permissions: &str, service: &str) -> Result<()> {
    let policy = if playback {
        "continuesIfPossible"
    } else {
        "pauses"
    };
    let video =
        format!(r#"video "assets/clip.mp4" audiovisualBackgroundPlaybackPolicy="{policy}""#);
    verify_media(&video, None, playback, permissions, service)
}

/// `config` is the `app.json` of an app folder that the check may read.
fn verify_media(
    media: &str,
    config: Option<serde_json::Value>,
    playback: bool,
    permissions: &str,
    service: &str,
) -> Result<()> {
    let opts = HybridVerifyOptions {
        unstripped_android: Some("android.so".into()),
        ..Default::default()
    };
    let exp = HybridExpectation {
        manifest: config.map(|json| contract::Manifest {
            json,
            id: "com.exact.story".into(),
            name: "Story".into(),
            declared: true,
        }),
        package: "com.exact.story".into(),
        world: None,
        min_sdk: 29,
        allow_cleartext: false,
    };
    let mut tools = MockTools::plain(&exp.package, false);
    let app = tools.tree.find("      E: application").unwrap();
    tools.tree.insert_str(app, permissions);
    tools.tree.push_str(service);
    let plan = compile_android_plan_bytes(&format!("component App:\n  view:\n    {media}\n"));
    let class = if playback {
        "PlaybackService"
    } else {
        "ExactActivity"
    };
    let apk = build_zip(
        &[
            ("AndroidManifest.xml", b"manifest", 0),
            ("resources.arsc", b"res", 0),
            (
                "classes.dex",
                &minimal_dex(&format!("Lexact/android/{class};")),
                0,
            ),
            ("assets/app.plan", &plan, 0),
            ("lib/arm64-v8a/libexact_android.so", &elf(PAGE), 0),
        ],
        true,
    );
    verify_hybrid_with(&apk, &opts, &exp, &tools).map(|_| ())
}

#[test]
fn only_the_private_playback_service_belongs_to_the_host() {
    verify(true, PERMISSIONS, SERVICE).unwrap();
    for (old, new) in [
        ("false", "true"),
        ("0x00000002", "0x00000004"),
        ("PlaybackService", "AnotherService"),
        ("=true", "=true\n              E: intent-filter (line=7)"),
    ] {
        assert!(
            verify(true, PERMISSIONS, &SERVICE.replace(old, new)).is_err(),
            "{old}"
        );
    }
    assert!(verify(true, PERMISSIONS, &SERVICE.repeat(2)).is_err());
}

#[test]
fn an_audio_has_the_service_exactly_with_the_playback_session() {
    let with = |config| {
        verify_media(
            r#"audio "assets/chapter.mp3""#,
            config,
            true,
            PERMISSIONS,
            SERVICE,
        )
    };
    let without = |config| verify_media(r#"audio "assets/chapter.mp3""#, config, false, "", "");
    let playback = || Some(serde_json::json!({"audio_session": "playback"}));
    with(playback()).unwrap();
    assert!(without(playback()).is_err());
    without(Some(serde_json::json!({}))).unwrap();
    assert!(with(Some(serde_json::json!({}))).is_err());
    // Without the app's folder, the check does not know which of the two builds it reads.
    with(None).unwrap();
    without(None).unwrap();
}

#[test]
fn a_continuing_video_has_the_service_without_the_apps_folder_too() {
    let video =
        r#"video "assets/clip.mp4" audiovisualBackgroundPlaybackPolicy="continuesIfPossible""#;
    assert!(verify_media(video, None, false, "", "").is_err());
}

#[test]
fn foreground_video_has_no_service_permissions() {
    verify(false, "", "").unwrap();
    for permission in PERMISSIONS.split_inclusive("\"\n") {
        assert!(verify(false, permission, "").is_err());
    }
}

#[test]
fn background_playback_requires_each_permission_once() {
    assert!(verify(
        true,
        &PERMISSIONS.replace("_MEDIA_PLAYBACK", "_OTHER"),
        SERVICE
    )
    .is_err());
    assert!(verify(true, &PERMISSIONS.repeat(2), SERVICE).is_err());
}
