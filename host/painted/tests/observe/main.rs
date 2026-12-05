//! Tests Observe's painted-host launch parts against a local sink. A separate
//! test binary because it installs a panic hook and sets process environment.
#![cfg(unix)]

mod observe {
    include!("../../../../modules/observe/linux/launch.rs");

    #[cfg(test)]
    mod tests;
    #[cfg(test)]
    mod wire;
}

#[allow(dead_code)]
mod android {
    include!("../../../../modules/observe/android/launch.rs");

    #[cfg(not(target_os = "android"))]
    fn property(_: &std::ffi::CStr) -> Option<String> {
        None
    }

    #[test]
    fn the_apk_names_the_version_and_build_number() {
        let dir = crate::TestDir::new("observe-android-version");
        let service = Service::new(
            Map::new(),
            &json!({}),
            false,
            dir.to_path_buf(),
            "session".into(),
            0.,
        );
        let app = json!({ "id": "com.example.app", "version": "0.9" });
        let attribute = |meta: Map<String, Value>, key: &str| {
            service.resource(&Value::Object(meta))["attributes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|a| a["key"] == key)
                .map(|a| a["value"]["stringValue"].clone())
        };
        assert_eq!(
            attribute(build_meta(&app, &json!({}), false), "service.version"),
            Some(json!("0.9")),
            "without the APK's version, app.json's"
        );
        std::env::set_var("EXACT_ANDROID_VERSION_NAME", "1.2.0");
        std::env::set_var("EXACT_ANDROID_VERSION_CODE", "42");
        let meta = build_meta(&app, &json!({}), false);
        std::env::remove_var("EXACT_ANDROID_VERSION_NAME");
        std::env::remove_var("EXACT_ANDROID_VERSION_CODE");
        assert_eq!(
            attribute(meta.clone(), "service.version"),
            Some(json!("1.2.0"))
        );
        assert_eq!(attribute(meta, "expo.app.build_number"), Some(json!("42")));
    }

    #[test]
    fn the_device_model_is_named_as_expo_observe_names_it() {
        let name = |maker: &str, model: &str| device_model(Some(maker.into()), Some(model.into()));
        assert_eq!(name("Google", "Pixel 8"), Some("Google Pixel 8".into()));
        assert_eq!(name("HUAWEI", "HUAWEI P30"), Some("HUAWEI P30".into()));
        assert_eq!(
            device_model(None, Some("Pixel 8".into())),
            Some("Pixel 8".into())
        );
    }

    /// `EXACT_EAS_BUILD_ID` is process-wide: the tests that set it take turns.
    static EAS_BUILD_ID: std::sync::Mutex<()> = std::sync::Mutex::new(());
    const BUILD_ID: &str = "0b4c5a1e-3f0d-4c62-9d1a-7e2f8b6c4d10";

    #[test]
    fn an_eas_build_id_is_sent_only_as_a_uuid() {
        let _env = EAS_BUILD_ID.lock().unwrap_or_else(|e| e.into_inner());
        let dir = crate::TestDir::new("observe-android-eas-build");
        let service = Service::new(
            Map::new(),
            &json!({}),
            false,
            dir.to_path_buf(),
            "session".into(),
            0.,
        );
        let build_id = |id: &str| {
            std::env::set_var("EXACT_EAS_BUILD_ID", id);
            let meta = build_meta(&json!({ "id": "com.example.app" }), &json!({}), false);
            std::env::remove_var("EXACT_EAS_BUILD_ID");
            service.resource(&Value::Object(meta))["attributes"]
                .as_array()
                .unwrap()
                .iter()
                .find(|a| a["key"] == "expo.eas_build.id")
                .map(|a| a["value"]["stringValue"].clone())
        };
        assert_eq!(build_id(BUILD_ID), Some(json!(BUILD_ID)));
        assert_eq!(
            build_id(&BUILD_ID.to_uppercase()),
            Some(json!(BUILD_ID.to_uppercase()))
        );
        // Observe would drop the resource: not a UUID, and one whose variant is not RFC 9562's.
        assert_eq!(build_id("local-build"), None);
        assert_eq!(build_id("0b4c5a1e-3f0d-4c62-0d1a-7e2f8b6c4d10"), None);
    }

    #[test]
    fn a_crash_keeps_its_own_builds_eas_build_id() {
        let _env = EAS_BUILD_ID.lock().unwrap_or_else(|e| e.into_inner());
        let dir = crate::TestDir::new("observe-android-crash-eas-build");
        let app = json!({ "id": "com.example.app" });
        let record = json!({
            "session": "crashed", "sessionStart": 1.0, "time": 2.0, "type": "panic", "message": "boom",
            "meta": build_meta(&app, &json!({}), false),
        });
        std::fs::write(dir.join("pending-crashed.json"), record.to_string()).unwrap();
        std::env::set_var("EXACT_EAS_BUILD_ID", BUILD_ID);
        let s = Service::new(
            Map::new(),
            &app,
            false,
            dir.to_path_buf(),
            "next".into(),
            3.0,
        );
        std::env::remove_var("EXACT_EAS_BUILD_ID");
        assert_eq!(s.sessions["next"]["meta"]["easBuildId"], BUILD_ID);
        assert_eq!(
            s.sessions["crashed"]["meta"].get("easBuildId"),
            None,
            "the build that crashed had none"
        );
    }

    #[test]
    fn replacing_the_android_apk_starts_a_cold_launch() {
        let dir = crate::TestDir::new("observe-android-build");
        let apk = dir.join("app.apk");
        let previous = std::env::var_os("EXACT_ANDROID_APK");
        std::env::set_var("EXACT_ANDROID_APK", &apk);
        std::fs::write(&apk, b"app build 1").unwrap();
        let service = Service::new(
            Map::new(),
            &json!({}),
            false,
            dir.to_path_buf(),
            "session".into(),
            0.,
        );
        let boot = Some("same-os-boot".to_owned());
        let first = build_identity();
        assert!(first.is_some(), "the APK must identify the build");
        assert_eq!(
            service.launch_type_for(boot.clone(), first.clone(), false),
            "cold"
        );
        assert_eq!(
            service.launch_type_for(boot.clone(), build_identity(), false),
            "warm"
        );
        let modified = std::fs::metadata(&apk).unwrap().modified().unwrap();
        std::fs::write(&apk, b"app build 2").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&apk)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        assert_ne!(build_identity(), first, "an app update changed the build");
        assert_eq!(
            service.launch_type_for(boot.clone(), build_identity(), false),
            "cold"
        );
        assert_eq!(
            service.launch_type_for(boot.clone(), build_identity(), false),
            "warm"
        );
        assert_eq!(
            service.launch_type_for(boot.clone(), build_identity(), true),
            "cold"
        );
        std::fs::remove_file(&apk).unwrap();
        assert_eq!(
            service.launch_type_for(boot, build_identity(), false),
            "cold"
        );
        match previous {
            Some(value) => std::env::set_var("EXACT_ANDROID_APK", value),
            None => std::env::remove_var("EXACT_ANDROID_APK"),
        }
    }
}

/// An empty directory `<name>-<pid>` under the temp dir, removed when dropped.
struct TestDir(std::path::PathBuf);

impl TestDir {
    fn new(name: &str) -> TestDir {
        let dir = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TestDir(dir)
    }
}

impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl std::ops::Deref for TestDir {
    type Target = std::path::Path;
    fn deref(&self) -> &std::path::Path {
        &self.0
    }
}
