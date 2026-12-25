//! Services, the app's own permission and AIDL files, which published libraries declare in parts.

use super::{approved, class_file, resource_app};

/// The element that a refusal prints for the app's manifest.
fn printed(error: &str) -> String {
    let xml = |line: &&str| line.starts_with('<');
    error.lines().filter(xml).collect()
}

#[test]
fn seeded_a_refusal_prints_one_service_for_the_parts_of_its_libraries() {
    let part = |attributes: &str, key: &str| {
        format!(
            r#"<service android:name="sdk.Discovery" {attributes} android:exported="false">
                <meta-data android:name="{key}" android:value="sdk.Registrar"/></service>"#
        )
    };
    let messages = format!(
        r#"<service android:name="sdk.Messages" android:directBootAware="true" android:exported="false">
            <intent-filter><action android:name="sdk.WAKE"/></intent-filter>
            <intent-filter android:priority="-500"><action android:name="sdk.MESSAGE"/></intent-filter>
        </service>{}"#,
        part("", "sdk.parts:sdk.MessagesRegistrar")
    );
    let common = part(
        r#"android:directBootAware="true" tools:targetApi="n""#,
        "sdk.parts:sdk.CommonRegistrar",
    );
    let jobs = r#"<service android:name="sdk.Discovery" android:exported="false"/>
        <service android:name="sdk.Messages" android:exported="false"/>
        <service android:name="sdk.Job" android:exported="false" android:permission="sdk.BIND"/>"#;
    let inputs = [
        ("messages", messages.as_str()),
        ("common", &common),
        ("jobs", jobs),
    ];
    let error = approved("", &inputs).unwrap_err();
    let heading = "Approve application/service sdk.Discovery from common, jobs, messages with this element in android/AndroidManifest.xml";
    assert!(error.contains(heading), "{error}");
    let approval = printed(&error);
    let merged = approved(&approval, &inputs).unwrap();
    for text in [
        r#"<service android:name="sdk.Discovery" android:directBootAware="true" android:exported="false">"#,
        r#"<service android:name="sdk.Messages" android:directBootAware="true" android:exported="false"><intent-filter android:priority="-500">"#,
        r#"<service android:name="sdk.Job" android:exported="false" android:permission="sdk.BIND">"#,
        "sdk.parts:sdk.CommonRegistrar",
        "sdk.parts:sdk.MessagesRegistrar",
    ] {
        assert_eq!(merged.matches(text).count(), 1, "{text} in {merged}");
    }
    let wake = r#"<intent-filter><action android:name="sdk.WAKE"/></intent-filter>"#;
    let filter = r#"<intent-filter android:priority"#;
    let reordered = approval
        .replace(wake, "")
        .replace(filter, &format!("{wake}{filter}"));
    assert_ne!(reordered, approval);
    assert_eq!(approved(&reordered, &inputs).unwrap(), merged);
    let fewer = approved(&approval, &inputs[1..]).unwrap();
    assert!(fewer.contains("CommonRegistrar") && !fewer.contains("MessagesRegistrar"));
    assert!(!fewer.contains("sdk.MESSAGE"), "{fewer}");
    let jobs = approved(&approval, &inputs[2..]).unwrap();
    assert!(!jobs.contains("directBootAware"), "{jobs}");

    for (value, changed) in [
        ("sdk.CommonRegistrar", "sdk.OtherRegistrar"),
        ("sdk.Registrar", "sdk.Other"),
        ("-500", "500"),
        ("sdk.MESSAGE", "sdk.OTHER"),
        (r#"directBootAware="true""#, r#"directBootAware="false""#),
        ("sdk.BIND", "sdk.OPEN"),
        (r#" android:permission="sdk.BIND""#, ""),
    ] {
        let changed = approval.replace(value, changed);
        let error = approved(&changed, &inputs).unwrap_err();
        assert!(error.contains("Approve application/service"), "{error}");
    }
    let remove =
        r#"<service android:name="sdk.Discovery" tools:node="remove" tools:selector="common"/>"#;
    let removed = approved(remove, &inputs[1..2]).unwrap();
    assert!(!removed.contains("sdk.Discovery"));
}

#[test]
fn seeded_a_refusal_prints_what_a_library_declares_now() {
    let receiver = |key: &str| {
        format!(
            r#"<receiver android:name="sdk.Boot" android:exported="false">
                <meta-data android:name="{key}" android:value="1"/></receiver>"#
        )
    };
    let after = receiver("sdk.after");
    let inputs = [("boot", after.as_str())];
    let error = approved(&receiver("sdk.before"), &inputs).unwrap_err();
    let merged = approved(&printed(&error), &inputs).unwrap();
    assert!(!merged.contains("sdk.before"), "{merged}");
}

#[test]
fn seeded_an_exported_component_needs_a_permission() {
    let provider = r#"<provider android:name="sdk.Init" android:authorities="${applicationId}.init"
        android:directBootAware="true" android:exported="false" android:initOrder="100"/>"#;
    approved(provider, &[("sdk", provider)]).unwrap();
    for (value, changed) in [("100", "first"), ("=\"true\"", "=\"yes\"")] {
        let changed = provider.replace(value, changed);
        assert!(approved(&changed, &[("sdk", &changed)]).is_err(), "{value}");
    }
    for tag in ["service", "receiver"] {
        let private = format!(r#"<{tag} android:name="sdk.Alarm" android:exported="false"/>"#);
        approved(&private, &[("sdk", &private)]).unwrap();
        assert!(approved("", &[("sdk", &private)]).is_err());
        let open = private.replace("false", "true");
        let error = approved(&open, &[("sdk", &open)]).unwrap_err();
        assert!(error.contains("exported without a permission"), "{error}");
        // The library's own element stays refused, but the app can do without it.
        let remove = open.replace(r#"android:exported="true""#, r#"tools:node="remove""#);
        assert!(!approved(&remove, &[("sdk", &open)])
            .unwrap()
            .contains("sdk.Alarm"));
        let guarded = open.replace("/>", r#" android:permission="sdk.BIND"/>"#);
        approved(&guarded, &[("sdk", &guarded)]).unwrap();
    }
}

#[test]
fn seeded_a_component_keeps_what_published_libraries_write() {
    let library = r#"<service android:name="sdk.Jobs$Service" android:enabled="@bool/sdk_jobs"
        android:exported="false" tools:ignore="MissingClass,Instantiatable" tools:node="merge">
        <meta-data android:name="sdk.Jobs$Service.PROVIDER" android:value="sdk.Config$Provider"/></service>"#;
    let error = approved("", &[("sdk", library)]).unwrap_err();
    let merged = approved(&printed(&error), &[("sdk", library)]).unwrap();
    let service = r#"<service android:name="sdk.Jobs$Service" android:enabled="@bool/sdk_jobs" android:exported="false"><meta-data android:name="sdk.Jobs$Service.PROVIDER" android:value="sdk.Config$Provider"/></service>"#;
    assert!(merged.contains(service), "{merged}");
    for (value, changed) in [
        ("sdk.Jobs$Service\"", "sdk.Jobs$\""),
        ("sdk.Jobs$Service\"", "${applicationId}.Jobs\""),
        ("@bool/sdk_jobs", "@string/sdk_jobs"),
        ("@bool/", "@bool/${"),
        (r#"exported="false""#, r#"exported="@bool/sdk_jobs""#),
        (r#"node="merge""#, r#"node="replace""#),
    ] {
        let changed = library.replace(value, changed);
        let error = approved(&changed, &[("sdk", &changed)]).unwrap_err();
        assert!(
            error.contains("unsupported Android contribution"),
            "{error}"
        );
    }
}

#[test]
fn seeded_only_a_service_of_a_module_changes_the_release_class() {
    use crate::native_views::libraries::release_source;
    use exact_module_schema::BundleContribution::AndroidComponent;
    let selected = |name: &str| {
        let component = exact_module_schema::android::Component {
            element: "service".into(),
            name: name.into(),
            attributes: Default::default(),
            metadata: Default::default(),
            filters: Vec::new(),
        };
        release_source("Marker", &[AndroidComponent(component)])
    };
    let plain = "package exact.android.app\n\ninternal class Marker\n";
    assert_eq!(selected("sdk.Messages"), plain);
    // Quoted, since a slug can be a word of Kotlin.
    assert!(selected("exact.local.when.Track$Service")
        .contains("(`exact`.`local`.`when`.`Track`.`Service`())"));
}

#[test]
fn seeded_one_approval_admits_a_permission_that_only_the_app_can_hold() {
    // Permissions stand beside the application element that `approved` writes.
    let root = |xml: &str| format!("</application>{xml}<application>");
    let library = root(
        r#"<permission android:name="${applicationId}.PRIVATE" android:protectionLevel="signature"/>
        <uses-permission android:name="${applicationId}.PRIVATE"/>"#,
    );
    let error = approved("", &[("sdk", &library)]).unwrap_err();
    assert_eq!(error.matches("Approve permission").count(), 1, "{error}");
    let merged = approved(&root(&printed(&error)), &[("sdk", &library)]).unwrap();
    for text in [
        r#"<permission android:name="${applicationId}.PRIVATE" android:protectionLevel="signature">"#,
        r#"<uses-permission android:name="${applicationId}.PRIVATE"/>"#,
    ] {
        assert_eq!(merged.matches(text).count(), 1, "{merged}");
    }
    assert_eq!(merged, approved(&library, &[("sdk", &library)]).unwrap());
    for (value, changed) in [
        ("signature", "normal"),
        ("${applicationId}", "com.other"),
        (".PRIVATE", ""),
    ] {
        let changed = library.replace(value, changed);
        assert!(approved(&changed, &[("sdk", &changed)]).is_err(), "{value}");
    }
}

#[test]
fn seeded_the_app_approves_the_class_that_makes_its_components() {
    let open = |attributes: &str| format!("</application><application {attributes}>");
    let library = open(r#"android:appComponentFactory="sdk.Factory""#);
    let error = approved("", &[("sdk", &library)]).unwrap_err();
    assert!(
        error.contains(r#"android:appComponentFactory="sdk.Factory""#),
        "{error}"
    );
    let merged = approved(&library, &[("sdk", &library)]).unwrap();
    assert!(merged.contains(r#"<application android:appComponentFactory="sdk.Factory""#));
    for other in [
        r#"android:appComponentFactory="sdk.Other""#,
        r#"android:appComponentFactory="exact.android.ExactActivity""#,
        r#"android:debuggable="true""#,
    ] {
        let other = open(other);
        assert!(approved(&other, &[("sdk", &library)]).is_err());
    }
}

#[test]
fn seeded_an_aidl_file_may_only_name_compiled_classes() {
    use crate::hybrid_fixture::zip;
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let path = root.join("modules/one/android/lib.aar");
    let [event, part] = ["sdk/Event", "sdk/Event$Part"].map(class_file);
    let jar = zip(
        &[
            ("sdk/Event.class", &event, 0),
            ("sdk/Event$Part.class", &part, 0),
        ],
        false,
        None,
    );
    let check = |aidl: &str| {
        let aar = zip(
            &[
                ("AndroidManifest.xml", b"<manifest/>", 0),
                ("aidl/sdk/Event.aidl", aidl.as_bytes(), 8),
                // Neither changes what the library does.
                ("baseline-prof.txt", b"HSPLsdk/Event;-><init>()V", 8),
                ("inspector.jar", b"inspector", 0),
                ("classes.jar", &jar, 0),
            ],
            false,
            None,
        );
        std::fs::write(&path, aar).unwrap();
        crate::check_manifests(&plan, &root, 29)
    };
    check("package sdk;\n\nparcelable Event;\n").unwrap();
    check("/* No interface here. */\npackage sdk; // sdk\n@JavaOnlyStableParcelable parcelable Event;\nparcelable Event.Part;").unwrap();
    let unsupported = "unsupported Android library contribution";
    for (aidl, reason) in [
        ("package sdk; interface Event { void send(); }", unsupported),
        (
            "package sdk; parcelable Event; interface Sender {}",
            unsupported,
        ),
        ("package sdk; parcelable Event { int id; }", unsupported),
        ("parcelable Event;", unsupported),
        (
            "package sdk; parcelable Event; parcelable Absent;",
            "no class sdk.Absent in this archive",
        ),
    ] {
        let error = check(aidl).unwrap_err();
        let entry = format!("lib.aar!/aidl/sdk/Event.aidl: {reason}");
        assert!(error.contains(&entry), "{error}");
    }
}
