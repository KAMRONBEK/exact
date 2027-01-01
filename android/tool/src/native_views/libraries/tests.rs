use super::{manifest, Libraries, Pin, Requests};
use crate::native_views::{
    sdk_tests::{class_file, finish, resource_app, run},
    stage_android_native_views,
};

mod approvals;
mod rules;

#[test]
fn seeded_shared_maven_pins_name_both_import_chains_on_conflict() {
    let mut graph = Libraries::default();
    let pin = |version: &str, digest: &str| Pin {
        key: "example:Leaf".into(),
        version: Some(version.into()),
        digest: digest.into(),
        via: format!("example:Scan:1 -> example:Leaf:{version}"),
    };
    graph.merge("local/one", pin("1", "a")).unwrap();
    graph.merge("local/two", pin("1", "a")).unwrap();
    assert_eq!(graph.pins.len(), 1);
    for conflicting in [pin("2", "a"), pin("1", "b")] {
        let err = graph.merge("local/two", conflicting).unwrap_err();
        assert!(
            err.contains("local/one -> example:Scan:1 -> example:Leaf:1")
                && err.contains("local/two -> example:Scan:1 -> example:Leaf:"),
            "{err}"
        );
    }
}

/// Read the rule itself. Staging an app for each spelling costs a unit's whole processor bound.
#[test]
fn seeded_aar_minimum_preserves_decimal_spellings() {
    for (value, want) in [
        (" 29 ", None),
        ("00000000029", None),
        ("+29", None),
        ("2_9", None),
        (" 030 ", Some("requires API 30")),
        ("invalid", Some("literal API level")),
        ("_29", Some("literal API level")),
    ] {
        let xml = format!(
            r#"<manifest package="example.widgets"><uses-sdk xmlns:android="http://schemas.android.com/apk/res/android" android:minSdkVersion="{value}"/></manifest>"#
        );
        let mut errors = Vec::new();
        let source = "widgets.aar!/AndroidManifest.xml".to_owned();
        manifest(
            (source, xml.into(), Some("widgets".into())),
            29,
            &mut Requests::new(),
            &mut errors,
            &mut Default::default(),
        );
        assert_eq!(
            errors.len(),
            usize::from(want.is_some()),
            "{value:?}: {errors:?}"
        );
        assert!(
            want.is_none_or(|text| errors[0].contains(text)),
            "{value:?}: {errors:?}"
        );
    }
}

#[test]
fn seeded_only_a_library_can_name_the_api_it_targets() {
    let xml = r#"<manifest package="example.widgets"><uses-sdk xmlns:android="http://schemas.android.com/apk/res/android" android:minSdkVersion="23" android:targetSdkVersion="35"/></manifest>"#;
    for (source, refused) in [
        ("widgets.aar!/AndroidManifest.xml", 0),
        ("AndroidManifest.xml", 1),
    ] {
        let mut errors = Vec::new();
        let input = (source.to_owned(), xml.into(), None);
        let mut requests = Requests::new();
        manifest(
            input,
            29,
            &mut requests,
            &mut errors,
            &mut Default::default(),
        );
        assert_eq!(errors.len(), refused, "{source}: {errors:?}");
    }
}

#[test]
fn seeded_an_aar_lint_suppression_does_not_lower_its_minimum() {
    let check = |source: &str, sdk: &str| {
        let xml = format!(
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" xmlns:tools="http://schemas.android.com/tools" package="example.widgets"><uses-sdk tools:ignore="GradleOverrides" {sdk}/></manifest>"#
        );
        let mut errors = Vec::new();
        manifest(
            (source.into(), xml.into(), None),
            29,
            &mut Requests::new(),
            &mut errors,
            &mut Default::default(),
        );
        errors
    };
    let aar = "widgets.aar!/AndroidManifest.xml";
    let min = r#"android:minSdkVersion="21""#;
    let accepted = check(aar, min);
    assert!(accepted.is_empty(), "{accepted:?}");
    let errors = check(aar, r#"android:minSdkVersion="31""#);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("requires API 31 but the app selects API 29"));
    for errors in [
        check("AndroidManifest.xml", min),
        check(aar, r#"tools:node="remove""#),
    ] {
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert!(errors[0].contains("unsupported uses-sdk"));
    }
}

#[test]
fn seeded_an_override_does_not_lift_the_minimum_of_the_library_it_names() {
    let library = |package: &str, sdk: &str| {
        let xml = format!(
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android" xmlns:tools="http://schemas.android.com/tools" package="{package}"><uses-sdk {sdk}/></manifest>"#
        );
        (format!("{package}.aar!/AndroidManifest.xml"), xml)
    };
    let check = |inputs: [(String, String); 2]| {
        let mut errors = Vec::new();
        for (source, xml) in inputs {
            let archive = Some(source.clone());
            manifest(
                (source, xml.into(), archive),
                29,
                &mut Requests::new(),
                &mut errors,
                &mut Default::default(),
            );
        }
        errors
    };
    let outer = r#"android:minSdkVersion="21" tools:overrideLibrary="sdk.inner, sdk.absent""#;
    let inner = |min| library("sdk.inner", &format!(r#"android:minSdkVersion="{min}""#));
    assert!(check([library("sdk.outer", outer), inner(29)]).is_empty());
    let errors = check([library("sdk.outer", outer), inner(31)]);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(
        errors[0].starts_with("sdk.inner.aar!/")
            && errors[0].contains("requires API 31 but the app selects API 29"),
        "{errors:?}"
    );
    let (_, own) = library("sdk.module", outer);
    let errors = check([("AndroidManifest.xml".into(), own), inner(29)]);
    assert_eq!(errors.len(), 1, "{errors:?}");
    assert!(errors[0].contains("unsupported uses-sdk"), "{errors:?}");
    let other = outer.replace("overrideLibrary", "node");
    assert_eq!(check([library("sdk.outer", &other), inner(29)]).len(), 1);
}

#[test]
fn speech_synthesis_installs_one_read_along_contract_and_only_queries_tts() {
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    let module = app.join("modules/speech-synthesis");
    for (file, content) in exact_module_schema::local::install::files("speech-synthesis").unwrap() {
        let path = module.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, content).unwrap();
    }
    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.reader","name":"Reader"},"packages":["local/speech-synthesis"]}"#,
    ).unwrap();
    let entry = app.join("app.contract");
    std::fs::write(&entry, r#"use speak, speechSynthesisEnd, cancelSpeech, speechSynthesisState, SpeechUtteranceInfo, SpeechSynthesisEnd, SpeechSynthesisState from "local/speech-synthesis"

component Reader:
  state line = 0
  resource word = speechSynthesisState() as shape SpeechSynthesisState
  mutation reading as shape SpeechUtteranceInfo then started
  mutation ended as shape SpeechSynthesisEnd parallel then advance
  action tea:
    send reading = speak(text="🍵を飲む", lang="ja-JP")
  action slowly:
    send reading = speak(text="🍵を飲む", lang="ja-JP", rate=0.6)
  action started(info: SpeechUtteranceInfo):
    send ended = speechSynthesisEnd(utterance=info.id)
  action advance(end: SpeechSynthesisEnd):
    if end.error == none:
      line = line + 1
  action stop:
    cancelSpeech(id=word.utterance)
  view:
    column:
      button "Tea" press=tea
      button "Slowly" press=slowly
      text `Line ${line}`
      button "Stop" press=stop
      text `${word.utterance} ${word.charIndex} ${word.charLength}`
"#).unwrap();
    for host in ["ios", "macos", "web", "android"] {
        contract::compile_path_ported_for_target(&entry, host).unwrap();
    }
    let plan = contract::compile_path(&entry).unwrap();
    let out = temp.path().join("stage");
    stage_android_native_views(&plan, &app, &out).unwrap();
    // A speech request must be replaceable while the engine loads the voice.
    let calls = std::fs::read_to_string(out.join("calls.kt")).unwrap();
    assert!(!calls.contains("local/speech-synthesis/speak"));
    let manifest = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert_eq!(
        manifest
            .matches("android.intent.action.TTS_SERVICE")
            .count(),
        1
    );
    assert!(!manifest.contains("RECORD_AUDIO"));
    assert!(!manifest.contains("CustomTabsService"));

    std::fs::write(
        app.join("app.json"),
        r#"{"app":{"id":"dev.exact.reader","name":"Reader"},"packages":["local/speech-synthesis","@exact/in-app-browser"]}"#,
    ).unwrap();
    std::fs::write(
        &entry,
        r#"use openBrowser, BrowserResult from "@exact/in-app-browser"
use speak, SpeechUtteranceInfo from "local/speech-synthesis"
component Reader:
  mutation source as shape BrowserResult
  mutation reading as shape SpeechUtteranceInfo
  action link:
    send source = openBrowser(url="https://www.rfc-editor.org/")
  action read:
    send reading = speak(text="🍵を飲む", lang="ja-JP")
  view:
    column:
      button "Source" press=link
      button "Read" press=read
"#,
    )
    .unwrap();
    let both = contract::compile_path_for_build(&entry, Default::default(), Some("android"))
        .unwrap()
        .compiled
        .0
        .unwrap()
        .0;
    let out = temp.path().join("with-browser");
    stage_android_native_views(&both, &app, &out).unwrap();
    let combined = std::fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert_eq!(combined.matches("<queries>").count(), 1);
    assert!(combined.contains("CustomTabsService"));
    assert_eq!(
        combined
            .matches("android.intent.action.TTS_SERVICE")
            .count(),
        1
    );

    let path = module.join("android/AndroidManifest.xml");
    let wrong = std::fs::read_to_string(&path)
        .unwrap()
        .replace("TTS_SERVICE", "OTHER");
    std::fs::write(path, wrong).unwrap();
    assert!(crate::check_manifests(&plan, &app, 29)
        .unwrap_err()
        .contains("queries"));
}

// All cases inspect one staging attempt. Only the immutable report survives the temporary app.
fn report() -> &'static str {
    static REPORT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    REPORT.get_or_init(|| {
        let (tmp, plan) = resource_app();
        let root = tmp.path().join("app");
        let out = tmp.path().join("stage");
        run(&root, "python3", &["-I", "-c", r#"
from pathlib import Path
import io, json, zipfile

app = Path('app.json')
config = json.loads(app.read_text())
config['android'] = {'permissions': ['android.permission.INTERNET']}
app.write_text(json.dumps(config))

manifest = '''<manifest xmlns:android="http://schemas.android.com/apk/res/android" package="example.map">
    <application><provider/></application>
    <uses-feature android:name="android.hardware.wifi" android:required="false"/>
    <uses-permission android:name="android.permission.INTERNET"/>
    <uses-permission android:name="android.permission.ACCESS_FINE_LOCATION"/>
    <uses-permission android:name="android.permission.ACCESS_COARSE_LOCATION"/>
</manifest>'''
one = Path('modules/one/android')
with zipfile.ZipFile(one/'map.aar', 'w') as z:
    z.writestr('AndroidManifest.xml', manifest)
    z.writestr('proguard.txt', '''# library
-dontshrink
-keep class example.map.Render { *; } -printmapping file
-dontobfuscate
-dontoptimize
-include other.pro
@file
-printseeds
-ignorewarnings
''')
    for path in ['jni/arm64-v8a/librender.so', 'prefab/modules/render/include/map.hpp',
                 'res/../escape.xml', 'libs/empty.jar',
                 'res/layout/card', 'res/layout/card.binarypb', 'res/raw/info.other.binarypb',
                 'res/xml/assist.png', 'res/layout/shader.glsl', 'res/raw/shader.other.glsl']:
        z.writestr(path, 'data')
# A streaming ZIP writer puts the sizes and CRC after the entry.
class Stream(io.BytesIO):
    def seek(self, *args):
        raise io.UnsupportedOperation()
stream = Stream()
with zipfile.ZipFile(stream, 'w', zipfile.ZIP_DEFLATED) as z:
    z.comment = b'widgets'
    z.writestr('AndroidManifest.xml', manifest.encode('utf-16'))
(one/'widgets.aar').write_bytes(stream.getvalue())
two = Path('modules/two/android')
(two/'broken.aar').write_bytes(b'invalid')
(two/'empty.jar').write_bytes(b'invalid')
with zipfile.ZipFile(two/'invalid.aar', 'w') as z:
    z.writestr('AndroidManifest.xml', '<')
with zipfile.ZipFile(two/'widgets.aar', 'w') as z:
    z.writestr('AndroidManifest.xml', '<!DOCTYPE manifest>' + manifest)
"#]);
        let report = stage_android_native_views(&plan, &root, &out).unwrap_err();
        assert!(!out.exists());
        let checked = crate::check_manifests(&plan, &root, 29).unwrap_err();
        for issue in report.lines().filter(|line| ["!/AndroidManifest.xml", "!/proguard.txt", "!/jni/"].iter().any(|member| line.contains(member))) {
            assert!(checked.lines().any(|line| line == issue), "{issue} missing from {checked}");
        }
        report
    })
}

fn expect_issue(path: &str, problem: &str, remedy: &str) {
    assert!(
        report()
            .lines()
            .any(|line| line.contains(path) && line.contains(problem) && line.contains(remedy)),
        "{path} lacks {problem} or {remedy} in {}",
        report()
    );
}

#[test]
fn seeded_corrupt_manifest_keeps_the_packaging_error() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    // The ZIP fixture leaves the checksum zero.
    let aar =
        crate::hybrid_fixture::build_zip(&[("AndroidManifest.xml", b"<manifest/>", 0)], false);
    std::fs::write(root.join("modules/one/android/corrupt.aar"), aar).unwrap();
    let err = stage_android_native_views(&plan, &root, &tmp.path().join("out")).unwrap_err();
    assert!(
        err.starts_with("local/one -> corrupt.aar:")
            && err.contains("Bad CRC-32")
            && !err.contains("Traceback"),
        "{err}"
    );
    assert!(crate::check_manifests(&plan, &root, 29)
        .unwrap_err()
        .contains("Bad CRC-32"));
}

#[test]
fn seeded_aar_bad_jar_and_manifest_do_not_hide_other_entries() {
    for path in [
        "one -> map.aar!/libs/empty.jar",
        "two -> broken.aar",
        "two -> empty.jar",
        "two -> invalid.aar!/AndroidManifest.xml",
    ] {
        expect_issue(&format!("local/{path}:"), "Supply", "valid");
    }
    assert!(!report().contains("Traceback"));
}

#[test]
fn seeded_aar_feature_after_an_unsupported_component() {
    let path = "local/one -> map.aar!/AndroidManifest.xml";
    expect_issue(path, "application/provider", "use a library");
    expect_issue(path, "uses-feature android.hardware.wifi", "Use a library");
}

fn unsupported_entry(file: &str, remedy: &str) {
    expect_issue(
        &format!("local/one -> map.aar!/{file}:"),
        "unsupported",
        remedy,
    );
}

#[test]
fn seeded_aar_consumer_rules() {
    for (line, option) in [
        (2, "-dontshrink"),
        (3, "-printmapping"),
        (4, "-dontobfuscate"),
        (5, "-dontoptimize"),
        (6, "-include"),
        (7, "@file"),
        (8, "-printseeds"),
        (9, "-ignorewarnings"),
    ] {
        expect_issue(&format!("map.aar!/proguard.txt:{line}:"), option, "Remove");
    }
}

#[test]
fn seeded_aar_native_code() {
    expect_issue(
        "local/one -> map.aar!/jni/arm64-v8a/librender.so:",
        "missing approval",
        "app.json android.contributions",
    );
}

#[test]
fn seeded_aar_resource_path() {
    for file in [
        "res/../escape.xml",
        "res/layout/card",
        "res/layout/card.binarypb",
        "res/raw/info.other.binarypb",
        "res/xml/assist.png",
        "res/layout/shader.glsl",
        "res/raw/shader.other.glsl",
    ] {
        unsupported_entry(file, "supported resource paths");
    }
}

#[test]
fn seeded_aar_permissions_keep_their_sources_across_archives_and_packages() {
    assert!(!report().contains("INTERNET"));
    assert_eq!(
        report()
            .matches("missing approval for android.permission")
            .count(),
        6,
        "{}",
        report()
    );
    for archive in ["one -> map", "one -> widgets", "two -> widgets"] {
        let path = format!("local/{archive}.aar!/AndroidManifest.xml");
        for name in ["ACCESS_FINE_LOCATION", "ACCESS_COARSE_LOCATION"] {
            expect_issue(&path, name, "app.json android.permissions");
        }
    }
}

#[test]
fn seeded_missing_host_kotlin_names_the_setting_without_a_traceback() {
    let tmp = tempfile::tempdir().unwrap();
    let output = std::process::Command::new("python3")
        .args(["-I", "-c", super::STAGE])
        .arg(tmp.path())
        .args([super::KOTLIN, "", "false"])
        .env("KOTLIN_STDLIB", tmp.path().join("absent.jar"))
        .output()
        .unwrap();
    let error = String::from_utf8(output.stderr).unwrap();
    assert!(!output.status.success());
    assert!(
        error.contains("KOTLIN_STDLIB") && !error.contains("Traceback"),
        "{error}"
    );
}

#[test]
fn seeded_library_manifest_requires_the_apps_exact_approval() {
    use std::fs;
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let dir = root.join("modules/one/android");
    let out = tmp.path().join("out");
    let app = root.join("android/AndroidManifest.xml");
    fs::create_dir(root.join("android")).unwrap();
    let xml = r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"
        xmlns:tools="http://schemas.android.com/tools" package="example.store">
        <uses-permission android:name="example.LOCATION"/>
        <uses-feature android:name="android.hardware.wifi" android:required="false"/>
        <queries>
          <intent><action android:name="example.BIND"/></intent>
          <intent><action android:name="example.TEST"/></intent>
          <package android:name="example.companion"/>
          <provider android:authorities="com.my-app.provider"/>
          <provider android:name="example.Link" android:authorities="example.link"/>
        </queries>
        <application>
          <meta-data android:name="example.version" android:value="9.1.0"/>
          <activity android:name="example.Proxy" android:exported="false" android:configChanges="keyboard|orientation" android:theme="@android:style/Theme.Translucent.NoTitleBar"/>
          <activity android:name="example.ProxyV2" android:exported="false" android:launchMode="singleTop"/>
        </application>
    </manifest>"#;
    let classes = tmp.path().join("classes.jar");
    let [proxy, second] = ["example/Proxy", "example/ProxyV2"].map(class_file);
    let jar = crate::hybrid_fixture::zip(
        &[
            ("example/Proxy.class", &proxy, 0),
            ("example/ProxyV2.class", &second, 0),
        ],
        false,
        None,
    );
    fs::write(&classes, jar).unwrap();
    let library = |text: &str| {
        run(
            &dir,
            "python3",
            &[
                "-I",
                "-c",
                r#"
import sys, zipfile
with zipfile.ZipFile("store.aar", "w") as z:
    z.writestr("AndroidManifest.xml", sys.argv[1])
    z.write(sys.argv[2], "classes.jar")
"#,
                text,
                classes.to_str().unwrap(),
            ],
        );
    };
    let refused = |needle: &str| {
        let err = crate::check_manifests(&plan, &root, 29).unwrap_err();
        assert!(err.contains(needle), "{err}");
        assert_eq!(
            err,
            stage_android_native_views(&plan, &root, &out).unwrap_err()
        );
        assert!(!out.exists());
    };
    library(xml);
    refused("android/AndroidManifest.xml");
    let approved = xml.replace(
        "example.LOCATION\"",
        r#"example.LOCATION" tools:node="remove" tools:selector="example.store""#,
    );
    fs::write(&app, approved.replace("example.store", "example.other")).unwrap();
    refused("matched 0 declarations");
    fs::write(&app, approved.replace("9.1.0", "8.0.0")).unwrap();
    refused("example.version");
    fs::write(&app, &approved).unwrap();
    library(&xml.replace(
        "<intent><action android:name=\"example.BIND\"/></intent>",
        "<action android:name=\"example.BIND\"/>",
    ));
    refused("one action");
    library(&xml.replace("exported=\"false", "exported=\"true"));
    refused("example.Proxy");
    library(&xml.replace("required=\"false", "required=\"true"));
    refused("android.hardware.wifi");
    fs::write(
        &app,
        approved.replace(r#"android:required="false""#, r#"tools:node="remove""#),
    )
    .unwrap();
    refused("Cannot remove uses-feature");
    let missing = |s: &str| s.replace("example.ProxyV2", "example.Missing");
    fs::write(&app, missing(&approved)).unwrap();
    library(&missing(xml));
    crate::check_manifests(&plan, &root, 29).unwrap();
    let error = stage_android_native_views(&plan, &root, &out).unwrap_err();
    assert!(
        error.contains("Missing Android activity example.Missing"),
        "{error}"
    );
    assert!(!out.exists());

    library(&xml.replace(r#"package="example.store""#, ""));
    fs::write(&app, &approved).unwrap();
    refused("matched 0 declarations");
    fs::write(
        &app,
        approved.replace(r#"tools:selector="example.store""#, ""),
    )
    .unwrap();
    crate::check_manifests(&plan, &root, 29).unwrap();
    stage_android_native_views(&plan, &root, &tmp.path().join("unscoped")).unwrap();

    fs::write(&app, &approved).unwrap();
    library(&xml.replace(
        "<intent>",
        r#"<intent tools:node="merge" tools:ignore="All">"#,
    ));
    crate::check_manifests(&plan, &root, 29).unwrap();
    stage_android_native_views(&plan, &root, &out).unwrap();
    let merged = fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    for name in [
        "example.BIND",
        "example.TEST",
        "example.companion",
        "example.Link",
        r#"<provider android:authorities="com.my-app.provider"/>"#,
        "example.version",
        "example.ProxyV2",
        "android.hardware.wifi",
    ] {
        assert_eq!(merged.matches(name).count(), 1, "{merged}");
    }
    assert!(!merged.contains("example.LOCATION"));
    let config = root.join("app.json");
    let mut settings: serde_json::Value =
        serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    settings["android"]["permissions"] = serde_json::json!(["example.LOCATION"]);
    fs::write(config, settings.to_string()).unwrap();
    fs::write(
        &app,
        approved.replace(
            "<queries>",
            r#"<uses-permission android:name="example.LOCATION"/><queries>"#,
        ),
    )
    .unwrap();
    let retained = tmp.path().join("retained");
    stage_android_native_views(&plan, &root, &retained).unwrap();
    assert!(fs::read_to_string(retained.join("AndroidManifest.xml"))
        .unwrap()
        .contains("example.LOCATION"));
    assert_ne!(
        fs::read(out.join("ExactModules.json")).unwrap(),
        fs::read(retained.join("ExactModules.json")).unwrap()
    );
    assert_eq!(merged.matches("android:exported=\"false\"").count(), 2);
    assert!(fs::read_to_string(out.join("activities.pro"))
        .unwrap()
        .contains("example.ProxyV2"));
}

fn selected(app: &str, inputs: &[(&str, &str)]) -> Result<Libraries, String> {
    let mut libs = Libraries::default();
    for (package, elements) in std::iter::once(("", app)).chain(inputs.iter().copied()) {
        read(&mut libs, package, elements);
    }
    libs.check("example.app")?;
    Ok(libs)
}

/// Read the application elements of a library, or of the app if `package` is empty.
fn read(libs: &mut Libraries, package: &str, elements: &str) {
    let xml = format!(
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"
        xmlns:tools="http://schemas.android.com/tools" package="{package}">
        <application>{elements}</application></manifest>"#
    );
    let archive = (!package.is_empty()).then(|| package.to_owned());
    let source = archive.as_deref().unwrap_or(super::APP).to_owned();
    manifest(
        (source, xml.into(), archive),
        29,
        &mut Requests::new(),
        &mut libs.refusals,
        &mut libs.approvals,
    );
}

fn approved(app: &str, inputs: &[(&str, &str)]) -> Result<String, String> {
    let libs = selected(app, inputs)?;
    exact_module_schema::android::assemble_android_manifest(
        &crate::hybrid_verify::hybrid_manifest(29, crate::TARGET_SDK),
        &libs.approvals.selected,
    )
}

#[test]
fn seeded_protected_components_match_the_whole_declaration() {
    let xml = r#"
        <provider android:name="sdk.Share" android:authorities="${applicationId}.share"
            android:exported="false" android:grantUriPermissions="true"/>
        <provider android:name="sdk.Sync" android:authorities="${applicationId}.sync"
            android:enabled="false" android:exported="true" android:grantUriPermissions="false">
            <intent-filter><action android:name="sdk.SYNC"/></intent-filter>
            <meta-data android:name="sdk.mode" android:value="local"/>
        </provider>
        <activity-alias android:name="sdk.Entry" android:targetActivity="sdk.Rationale"
            android:exported="true" android:permission="android.permission.START_VIEW_PERMISSION_USAGE">
            <intent-filter><action android:name="android.intent.action.VIEW_PERMISSION_USAGE"/>
            <category android:name="android.intent.category.HEALTH_PERMISSIONS"/></intent-filter>
        </activity-alias>
        <activity android:name="sdk.Rationale" android:exported="true">
            <intent-filter><action android:name="androidx.health.ACTION_SHOW_PERMISSIONS_RATIONALE"/></intent-filter>
        </activity>
        <receiver android:name="sdk.Install" android:permission="android.permission.DUMP"
            android:directBootAware="false" android:enabled="true" android:exported="true">
            <intent-filter><action android:name="sdk.INSTALL"/></intent-filter>
        </receiver>"#;
    let merged = approved(xml, &[("sdk.library", xml)]).unwrap();
    assert!(merged.find("sdk.Rationale").unwrap() < merged.find("sdk.Entry").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let routes = [("shop".into(), "/open?url=%s".into())].into();
    let linked =
        crate::native_views::protocol::stage(dir.path(), merged, &routes, &[], true, false)
            .unwrap();
    assert!(linked.contains("ExactDocumentActivity") && linked.contains("sdk.Entry"));
    for (value, changed) in [
        (".sync", ".other"),
        (
            r#"grantUriPermissions="true""#,
            r#"grantUriPermissions="false""#,
        ),
        (r#"exported="true""#, r#"exported="false""#),
        ("local", "remote"),
        ("sdk.INSTALL", "sdk.RUN"),
        ("DUMP", "INTERNET"),
        ("sdk.Rationale", "sdk.Other"),
        ("sdk.SYNC", "sdk.EXTRA"),
    ] {
        assert!(
            approved(xml, &[("sdk.library", &xml.replace(value, changed))]).is_err(),
            "{value}"
        );
    }
    for unsafe_xml in [
        xml.replace(r#"android:permission="android.permission.DUMP""#, ""),
        xml.replace(
            r#"grantUriPermissions="false""#,
            r#"grantUriPermissions="true""#,
        ),
        xml.replace("sdk.SYNC", "android.intent.action.MAIN"),
        xml.replace(r#"enabled="false""#, r#"enabled="true""#),
        xml.replace("sdk.Entry", "sdk.Rationale"),
        xml.replace("sdk.Entry", "exact.android.ExactDocumentActivity"),
        format!(
            r#"{xml}<provider android:name="sdk.Duplicate" android:authorities="${{applicationId}}.sync" android:exported="false"/>"#
        ),
        xml.replace(
            r#"targetActivity="sdk.Rationale"#,
            r#"targetActivity="sdk.Absent"#,
        ),
    ] {
        assert!(approved(&unsafe_xml, &[("sdk.library", &unsafe_xml)]).is_err());
    }
}

#[test]
fn seeded_startup_removal_respects_other_initializers() {
    let base = r#"<provider android:name="androidx.startup.InitializationProvider"
        android:authorities="${applicationId}.androidx-startup" android:exported="false" tools:node="merge"/>"#;
    let profile = base.replace("/>", r#"><meta-data android:name="profile.Install" android:value="androidx.startup"/></provider>"#);
    let other = profile.replace("profile.Install", "other.Start");
    let remove = r#"<provider android:name="androidx.startup.InitializationProvider"
        tools:node="remove" tools:selector="androidx.profileinstaller"/>"#;
    let both = format!(
        "{remove}{}",
        remove.replace("androidx.profileinstaller", "androidx.startup")
    );
    let inputs = [
        ("androidx.startup", base),
        ("androidx.profileinstaller", &profile),
        ("other", &other),
    ];
    assert!(!approved(&both, &inputs[..2]).unwrap().contains("<provider"));
    assert!(approved(&both, &inputs).is_err());
    assert!(approved(&format!("{both}{other}"), &inputs).is_err());
    let empty = [("androidx.startup", base), ("other", base)];
    let runtime = remove.replace("androidx.profileinstaller", "androidx.startup");
    assert!(approved(&format!("{runtime}{base}"), &empty).is_err());
    let merged = approved(&format!("{remove}{other}"), &inputs).unwrap();
    assert_eq!(merged.matches("<provider").count(), 1);
    assert!(merged.contains("other.Start") && !merged.contains("profile.Install"));
    assert!(approved(&other, &inputs).is_err());
    let all = profile.replace(
        "</provider>",
        r#"<meta-data android:name="other.Start" android:value="androidx.startup"/></provider>"#,
    );
    let merged = approved(&all, &inputs).unwrap();
    assert_eq!(merged.matches("<provider").count(), 1);
    assert!(merged.contains("profile.Install") && merged.contains("other.Start"));
    assert!(!approved(&all, &inputs[..2])
        .unwrap()
        .contains("other.Start"));
}

#[test]
fn seeded_selected_components_require_classes_only_for_real_entry_points() {
    let xml = r#"<provider android:name="androidx.startup.InitializationProvider"
        android:authorities="${applicationId}.startup" android:exported="false">
        <meta-data android:name="sdk.Init" android:value="androidx.startup"/>
        <meta-data android:name="sdk.mode" android:value="local"/>
    </provider>"#;
    let libs = selected(xml, &[("sdk", xml)]).unwrap();
    let mut errors = Vec::new();
    libs.runtime.validate(
        std::path::Path::new("."),
        &libs.approvals.selected,
        &mut errors,
    );
    assert_eq!(errors.len(), 2, "{errors:?}");
    for (kind, name) in [
        ("provider", super::approvals::STARTUP),
        ("initializer", "sdk.Init"),
    ] {
        assert!(errors
            .iter()
            .any(|e| e.contains(&format!("Missing Android {kind} {name}"))));
    }
}

#[test]
fn seeded_component_approval_matches_callback_addresses_themes_and_schemes() {
    let xml = r#"<activity android:name="sdk.Callback" android:exported="true" android:theme="@style/Auth">
        <intent-filter><action android:name="android.intent.action.VIEW"/>
        <data android:scheme="https" android:host="callback"/></intent-filter>
    </activity>"#;
    let check = |input: &str| approved(input, &[("sdk", input)]);
    for (field, value) in [
        ("callback", "${applicationId}"),
        ("@style/Auth", "@android:style/Theme.Translucent.NoTitleBar"),
        ("https", "my-app"),
        ("https", "auth+login"),
        ("https", "x"),
    ] {
        let changed = xml.replace(field, value);
        assert!(check(&changed).unwrap().contains(value));
        assert!(approved(xml, &[("sdk", &changed)]).is_err());
    }
    for invalid in ["my_app", "1auth", "+pay", ""] {
        assert!(check(&xml.replace("https", invalid)).is_err());
    }
    let provider = r#"<provider android:name="sdk.Sync" android:authorities="${applicationId}" android:exported="false"/>"#;
    check(provider).unwrap();
    for invalid in ["${applicationId}.", "${unknown}", "*"] {
        assert!(check(&provider.replace("${applicationId}", invalid)).is_err());
    }
}

#[test]
fn seeded_scoped_rules_and_jar_metadata() {
    use std::fs;
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let path = root.join("modules/one/android/lib.aar");
    let out = tmp.path().join("stage");
    let [bridge, model, tag] = ["sdk/Bridge", "sdk/Model", "sdk/Tag"].map(class_file);
    let library = |rules: &[u8]| {
        let jar = crate::hybrid_fixture::zip(
            &[
                ("sdk/Bridge.class", &bridge, 0),
                ("sdk/Model.class", &model, 0),
                ("sdk/Tag.class", &tag, 0),
                ("META-INF/proguard/bridge.pro", rules, 8),
            ],
            false,
            None,
        );
        fs::write(&path, crate::hybrid_fixture::zip(&[
            ("AndroidManifest.xml", b"<manifest/>", 0),
            ("classes.jar", &jar, 8),
            ("proguard.txt", b"# -dontoptimize\n-keep,allowoptimization class sdk.** { public <init>(); }\n-keepclassmembers class * extends sdk.Model { <fields>; }\n-dontwarn javax.annotation.**", 8)
        ], false, None)).unwrap();
    };
    library(b"-keep class sdk.\xff");
    let error = crate::check_manifests(&plan, &root, 29).unwrap_err();
    assert!(
        error.contains("bridge.pro: invalid consumer rules"),
        "{error}"
    );
    library(b"# configuration\n\n  @other.pro");
    let error = crate::check_manifests(&plan, &root, 29).unwrap_err();
    assert!(
        error.contains("bridge.pro:3: unsupported consumer rule @other.pro"),
        "{error}"
    );
    library(b"-keep class sdk.Bridge { *; }\n-printusage other");
    for error in [
        crate::check_manifests(&plan, &root, 29).unwrap_err(),
        stage_android_native_views(&plan, &root, &out).unwrap_err(),
    ] {
        assert!(
            error.contains("lib.aar!/classes.jar!/META-INF/proguard/bridge.pro:2:")
                && error.contains("-printusage"),
            "{error}"
        );
    }
    library(
        b"-keep, allowoptimization, allowobfuscation class sdk.Bridge, sdk.Model { *; }
-keep,includedescriptorclasses class sdk.Tag { native <methods>; }
-if class sdk.*
-keep class sdk.<1>Factory
-assumevalues class sdk.Flags { int level return -1; }
-assumenosideeffects class sdk.Log { void debug(...); }
-keepattributes Signature,*Annotation*",
    );
    crate::check_manifests(&plan, &root, 29).unwrap();
    stage_android_native_views(&plan, &root, &out).unwrap();
    let inventory: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("ExactLibraries.json")).unwrap()).unwrap();
    let groups = inventory["rules"].as_array().unwrap();
    let receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("ExactKeep.json")).unwrap()).unwrap();
    assert_eq!(
        receipt[1],
        serde_json::json!(["sdk.Bridge", "sdk.Model", "sdk.Tag"])
    );
    let source = "lib.aar!/classes.jar!/META-INF/proguard/bridge.pro";
    assert_eq!(
        receipt[2],
        serde_json::json!([
            format!("{source}:5 -assumevalues"),
            format!("{source}:6 -assumenosideeffects")
        ])
    );
    let archive = inventory["artifacts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["path"] == "lib.aar")
        .unwrap();
    // A machine that sets KOTLIN_STDLIB adds the host's Kotlin library to every app library's scope.
    let host = inventory["artifacts"].as_array().unwrap().iter();
    let host = host.filter(|a| a["module"] == super::KOTLIN);
    let mut scope = vec![archive["jars"]["classes.jar"].as_str().unwrap()];
    scope.extend(host.map(|a| a["digest"].as_str().unwrap()));
    scope.sort_unstable();
    let (defaults, groups) = groups.split_last().unwrap();
    assert_eq!(defaults["source"], "Android's default shrinker rules");
    assert_eq!(groups.len(), 2);
    for group in groups {
        assert_eq!(group["scope"], serde_json::json!(scope));
    }
    let rules = groups
        .iter()
        .flat_map(|g| g["directives"].as_array().unwrap())
        .map(|d| {
            let text = |d: &serde_json::Value| {
                format!("{}{}", d[0].as_str().unwrap(), d[1].as_str().unwrap())
            };
            match &d[2] {
                serde_json::Value::Null => text(d),
                condition => format!("{}\n{}", text(condition), text(d)),
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    for text in [
        "class sdk.Bridge, sdk.Model { *; }",
        "allowoptimization",
        "sdk.Model",
        "extends sdk.Model",
        "-dontwarn javax.annotation.**",
        "-if class sdk.*\n-keep class sdk.<1>Factory",
        "-keepattributes Signature,*Annotation*",
    ] {
        assert!(rules.contains(text), "{rules}");
    }
    assert!(
        !rules.contains("-dontoptimize") && !rules.contains("-assume"),
        "{rules}"
    );
    assert!(out.join("consumer-marker").exists(), "{rules}");
}

#[test]
#[ignore = "requires the Android SDK, aapt2, javac and R8_JAR"]
fn seeded_r8_limits_wildcards_and_keeps_discoverable_services() {
    use std::fs;
    if crate::link_fixture::ran_apart(
        "native_views::libraries::tests::seeded_r8_limits_wildcards_and_keeps_discoverable_services",
        "dev.exact.sdk",
    ) {
        return;
    }
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let module = root.join("modules/one/android");
    let out = tmp.path().join("stage");
    let descriptor = "META-INF/services/sdk.Probe";
    fs::write(
        root.join("Probe.java"),
        "package sdk; public interface Probe {}",
    )
    .unwrap();
    let mut javac = std::process::Command::new("javac");
    javac
        .current_dir(&root)
        .args(["--release", "8", "-d", ".", "Probe.java"]);
    for name in ["First", "Second", "Bridge", "Unrelated", "SecondPair"] {
        let file = format!("{name}.java");
        fs::write(
            root.join(&file),
            format!("package sdk; public class {name} implements Probe {{}}"),
        )
        .unwrap();
        javac.arg(file);
    }
    finish(&mut javac);
    let class = |name| fs::read(root.join(format!("sdk/{name}.class"))).unwrap();
    let jar = crate::hybrid_fixture::zip(
        &[
            ("sdk/Bridge.class", &class("Bridge"), 0),
            ("sdk/First.class", &class("First"), 0),
            ("sdk/Probe.class", &class("Probe"), 0),
            (descriptor, b"sdk.First # first\n", 0),
            ("META-INF/proguard/legacy.pro", b"-dontshrink", 0),
            (
                "META-INF/com.android.tools/r8-upto-1.0.0/old.pro",
                b"-printusage",
                0,
            ),
            (
                "META-INF/com.android.tools/r8-from-1.0.0-upto-99.0.0/active.pro",
                b"-keep public class sdk.Bridge\n-keep !public class sdk.First\n-keep class sdk.one.R$string { *; }",
                0,
            ),
            (
                "META-INF/com.android.tools/r8/common.pro",
                b"-dontwarn javax.annotation.**\n-dontnote dalvik.system.VMStack",
                0,
            ),
        ],
        false,
        None,
    );
    let aar = crate::hybrid_fixture::zip(
        &[
            (
                "AndroidManifest.xml",
                br#"<manifest package="sdk.one"/>"#,
                0,
            ),
            ("classes.jar", &jar, 0),
            (
                "res/values/strings.xml",
                br#"<resources><string name="title">One</string></resources>"#,
                0,
            ),
            (
                "proguard.txt",
                b"-keep class sdk.** { *; }\n-keep class sdk.Unrelated",
                0,
            ),
            (descriptor, b"sdk.Second\nsdk.First\n", 0),
        ],
        false,
        None,
    );
    fs::write(module.join("one.aar"), aar).unwrap();
    let other = crate::hybrid_fixture::zip(
        &[
            ("sdk/Unrelated.class", &class("Unrelated"), 0),
            ("sdk/Second.class", &class("Second"), 0),
            ("sdk/SecondPair.class", &class("SecondPair"), 0),
            (
                "META-INF/com.android.tools/r8-from-99.0.0/future.pro",
                b"-dontoptimize",
                0,
            ),
            (
                "META-INF/proguard/legacy.pro",
                b"-keepattributes Signature, EnclosingMethod
-if class sdk.Sec*d
-keep class sdk.Sec<1>dPair
-if class sdk.Fi*
-keep class sdk.Unrelated
-keep interface sdk.Unrelated
-keep @interface sdk.Unrelated
-keep enum sdk.Unrelated",
                0,
            ),
        ],
        false,
        None,
    );
    fs::write(root.join("modules/two/android/two.jar"), other).unwrap();
    crate::check_manifests(&plan, &root, 29).unwrap();
    stage_android_native_views(&plan, &root, &out).unwrap();
    let receipt: serde_json::Value =
        serde_json::from_slice(&fs::read(out.join("ExactKeep.json")).unwrap()).unwrap();
    assert_eq!(
        receipt[1],
        serde_json::json!(["sdk.Bridge", "sdk.one.R$string"])
    );
    assert_eq!(
        fs::read_to_string(out.join(descriptor)).unwrap(),
        "sdk.Second\nsdk.First\n"
    );
    let render = include_str!("../../../../hybrid/consumer_rules.py");
    let android = std::env::var("EXACT_ANDROID_JAR").unwrap();
    // No provider code here: the runtime stands in for its JAR.
    let empty = crate::hybrid_fixture::zip(&[("empty", b"", 0)], false, None);
    fs::write(root.join("empty.jar"), empty).unwrap();
    let empty = root.join("empty.jar");
    let empty = empty.to_str().unwrap();
    let kotlin = std::env::var("KOTLIN_STDLIB").unwrap_or(empty.into());
    run(&out, "python3", &["-I", "-c", render, ".", empty, &kotlin]);
    let rules = fs::read_to_string(out.join("consumer.pro")).unwrap();
    for rule in [
        "-dontwarn javax.annotation.**",
        "-dontnote dalvik.system.VMStack",
        "-keepattributes Signature,EnclosingMethod,InnerClasses",
    ] {
        assert!(rules.lines().any(|line| line == rule), "{rules}");
    }
    let r8 = std::env::var("R8_JAR").unwrap();
    let mut args = vec![
        "-cp",
        &r8,
        "com.android.tools.r8.R8",
        "--classfile",
        "--release",
        "--lib",
        &android,
        "--pg-conf",
        "consumer.pro",
        "--pg-conf",
        "activities.pro",
        "--output",
        "out.jar",
    ];
    let mut names = Vec::new();
    for f in fs::read_dir(&out).unwrap().flatten() {
        if f.path().extension().is_some_and(|x| x == "jar") {
            let bytes = fs::read(f.path()).unwrap();
            assert!(!crate::verify::library_entries(&bytes)
                .unwrap()
                .contains_key(descriptor));
            names.push(f.file_name().into_string().unwrap());
        }
    }
    args.extend(names.iter().map(String::as_str));
    run(&out, "java", &args);
    let result = fs::read(out.join("out.jar")).unwrap();
    let entries = crate::verify::library_entries(&result).unwrap();
    for name in [
        "Probe",
        "First",
        "Second",
        "Bridge",
        "SecondPair",
        "one/R$string",
    ] {
        assert!(
            entries.contains_key(format!("sdk/{name}.class").as_str()),
            "{name}"
        );
    }
    assert!(!entries.contains_key("sdk/Unrelated.class"));
}

#[test]
fn seeded_service_descriptors_require_selected_classes_and_valid_names() {
    use std::fs;
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let aar = crate::hybrid_fixture::zip(
        &[
            ("AndroidManifest.xml", b"<manifest/>", 0),
            ("META-INF/services/../entry", b"sdk.Other", 0),
            (
                "META-INF/services/sdk.Probe",
                b"sdk.Provider\nsdk.Broken name\n",
                0,
            ),
        ],
        false,
        None,
    );
    fs::write(root.join("modules/one/android/entry.aar"), aar).unwrap();
    for error in [
        crate::check_manifests(&plan, &root, 29).unwrap_err(),
        stage_android_native_views(&plan, &root, &tmp.path().join("stage")).unwrap_err(),
    ] {
        for text in [
            "invalid service name",
            "invalid provider name",
            "missing service class sdk.Probe",
            "missing service class sdk.Provider",
        ] {
            assert!(
                error
                    .lines()
                    .any(|line| line.contains("entry.aar!/META-INF/services/")
                        && line.contains(text)),
                "{error}"
            );
        }
    }
}

/// The refusals for one archive when `r8` is the only place where the stager can find an R8.
fn refusals(library: &std::path::Path, r8: &std::path::Path) -> Vec<String> {
    let report = finish(
        std::process::Command::new("python3")
            .args(["-I", "-c", super::STAGE, "", super::KOTLIN, "", "false"])
            .arg(library)
            .env("R8_JAR", r8)
            .env("ANDROID_HOME", library.parent().unwrap()),
    );
    let report: serde_json::Value = serde_json::from_slice(&report).unwrap();
    serde_json::from_value(report["refusals"].clone()).unwrap()
}

#[test]
fn seeded_a_library_with_resources_needs_a_package_that_javac_accepts() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("lib.aar");
    for (attribute, found) in [
        ("", Some("no package")),
        (r#" package="widgets""#, Some("package 'widgets'")),
        (r#" package="example.new""#, Some("package 'example.new'")),
        (r#" package="example.newer""#, None),
    ] {
        let manifest = format!("<manifest{attribute}/>");
        let entries: [(&str, &[u8], u16); 2] = [
            ("AndroidManifest.xml", manifest.as_bytes(), 0),
            ("res/values/strings.xml", b"<resources/>", 0),
        ];
        let aar = crate::hybrid_fixture::zip(&entries, false, None);
        std::fs::write(&path, aar).unwrap();
        let errors = refusals(&path, &tmp.path().join("absent.jar"));
        let expected = found.map(|found| {
            format!("lib.aar!/AndroidManifest.xml: expected an Android library package, found {found}. Set a qualified package name without Java keywords.")
        });
        assert_eq!(errors, Vec::from_iter(expected), "{attribute}");
    }
}

#[test]
fn seeded_a_text_entry_over_the_limit_is_refused_unread() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("lib.aar");
    let mut manifest = br#"<manifest package="example.widgets"/>"#.to_vec();
    manifest.resize(1 << 20, b' ');
    let mut long = manifest.clone();
    long.push(b' ');
    let aidl = "aidl/sdk/Item.aidl";
    let rules = "META-INF/proguard/lib.pro";
    let service = "META-INF/services/sdk.Bridge";
    for name in [
        "",
        "AndroidManifest.xml",
        "proguard.txt",
        aidl,
        rules,
        service,
    ] {
        let own = if name == "AndroidManifest.xml" {
            &long
        } else {
            &manifest
        };
        let mut entries: Vec<(&str, &[u8], u16)> = vec![("AndroidManifest.xml", own, 0)];
        if !["", "AndroidManifest.xml"].contains(&name) {
            entries.push((name, &long, 0));
        }
        let aar = crate::hybrid_fixture::zip(&entries, false, None);
        std::fs::write(&path, aar).unwrap();
        let errors = refusals(&path, &tmp.path().join("absent.jar"));
        let expected = (!name.is_empty()).then(|| {
            format!("lib.aar: {name} is 1048577 bytes, more than the limit of 1 MiB. Supply a valid JAR or AAR.")
        });
        assert_eq!(errors, Vec::from_iter(expected), "{name}");
    }
}

#[test]
fn seeded_a_false_entry_size_does_not_raise_the_memory() {
    // The directory of this archive declares one byte for a manifest of 48 MiB.
    const ARCHIVE: &str = r#"
import atexit, struct, sys, tracemalloc, zipfile
with zipfile.ZipFile(sys.argv[-1], 'w', zipfile.ZIP_DEFLATED) as z:
    z.writestr('AndroidManifest.xml', bytes(48 << 20))
with open(sys.argv[-1], 'r+b') as f:
    f.seek(f.read().index(b'PK\1\2') + 24)
    f.write(struct.pack('<I', 1))
tracemalloc.start()
atexit.register(lambda: print(tracemalloc.get_traced_memory()[1], file=sys.stderr))
"#;
    let tmp = tempfile::tempdir().unwrap();
    let output = std::process::Command::new("python3")
        .args(["-I", "-c", &[ARCHIVE, super::STAGE].concat()])
        .args(["", super::KOTLIN, "", "false"])
        .arg(tmp.path().join("lib.aar"))
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    let report = String::from_utf8_lossy(&output.stdout);
    assert!(report.contains("Bad CRC-32"), "{report}{errors}");
    let peak: usize = errors.trim().parse().unwrap();
    assert!(peak < 16 << 20, "{peak} bytes");
}

#[test]
fn seeded_a_text_entry_that_java_cannot_unpack_is_refused() {
    const ARCHIVE: &str = r#"
import sys, zipfile
with zipfile.ZipFile(sys.argv[1], 'w') as z:
    z.writestr('AndroidManifest.xml', '<manifest package="example.widgets"/>', int(sys.argv[2]))
"#;
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("lib.aar");
    // Stored, deflated, bzip2 and LZMA.
    for (method, refused) in [("0", false), ("8", false), ("12", true), ("14", true)] {
        finish(
            std::process::Command::new("python3")
                .args(["-I", "-c", ARCHIVE])
                .arg(&path)
                .arg(method),
        );
        let errors = refusals(&path, &tmp.path().join("absent.jar"));
        let expected = refused.then(|| {
            format!("lib.aar: AndroidManifest.xml has the compression method {method}, which Java cannot read. Supply a valid JAR or AAR.")
        });
        assert_eq!(errors, Vec::from_iter(expected), "{method}");
    }
}

#[test]
fn seeded_rule_folders_name_a_strict_version_and_need_no_installed_r8() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("lib.jar");
    let library = |folder: &str| {
        let targeted = format!("META-INF/com.android.tools/{folder}/a.pro");
        let entries: [(&str, &[u8], u16); 3] = [
            ("sdk/Bridge.class", b"class", 0),
            ("META-INF/proguard/legacy.pro", b"-printseeds legacy", 0),
            (&targeted, b"-printusage targeted", 0),
        ];
        let jar = crate::hybrid_fixture::zip(&entries, false, None);
        std::fs::write(&path, jar).unwrap();
        refusals(&path, &tmp.path().join("absent.jar")).join("\n")
    };
    for folder in ["r8-beta", "r8-from-8..0", "r8-from-.", "r8-upto-"] {
        let error = library(folder);
        assert!(
            error.contains(&format!(
                "lib.jar!/META-INF/com.android.tools/{folder}/a.pro: invalid R8 version folder"
            )),
            "{error}"
        );
    }
    for (folder, chosen) in [
        ("r8", "-printusage"),
        ("r8-from-1.0", "-printusage"),
        ("r8-upto-1.0", "-printseeds"),
        ("proguard", "-printseeds"),
    ] {
        let error = library(folder);
        assert!(
            error.contains(chosen) && error.lines().count() == 1,
            "{folder}: {error}"
        );
    }
}

#[test]
fn seeded_versioned_rules_refuse_an_r8_that_does_not_tell_its_version() {
    let tmp = tempfile::tempdir().unwrap();
    let class = class_file("sdk/Bridge");
    let entries: [(&str, &[u8], u16); 2] = [
        ("sdk/Bridge.class", &class, 0),
        ("META-INF/com.android.tools/r8-upto-8.0/a.pro", b"", 0),
    ];
    let path = tmp.path().join("lib.jar");
    let jar = crate::hybrid_fixture::zip(&entries, false, None);
    std::fs::write(&path, jar).unwrap();
    // The library holds no R8, so this command prints no version.
    let text = refusals(&path, &path).join("\n");
    assert!(text.contains("cannot read the version of R8"), "{text}");
}

#[test]
fn seeded_a_class_file_must_define_the_class_that_its_entry_names() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let out = tmp.path().join("stage");
    let class = class_file("sdk/Bridge");
    let stage = |entry| {
        let entries: [(&str, &[u8], u16); 1] = [(entry, &class, 0)];
        let jar = crate::hybrid_fixture::zip(&entries, false, None);
        std::fs::write(root.join("modules/one/android/lib.jar"), jar).unwrap();
        stage_android_native_views(&plan, &root, &out)
    };
    for entry in ["sdk/Other.class", "sdk/Bridge.CLASS"] {
        let error = stage(entry).unwrap_err();
        assert!(error.contains("does not define that class"), "{error}");
    }
    stage("sdk/Bridge.class").unwrap();
}

#[test]
fn seeded_an_adjacent_jar_without_classes_rules_or_services_is_refused() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let library = |name| {
        let jar = crate::hybrid_fixture::zip(&[(name, b"", 0)], false, None);
        std::fs::write(root.join("modules/one/android/lib.jar"), jar).unwrap();
        crate::check_manifests(&plan, &root, 29)
    };
    let error = library("META-INF/MANIFEST.MF").unwrap_err();
    assert!(
        error.contains("lib.jar: expected a compiled Android library"),
        "{error}"
    );
    library("META-INF/proguard/lib.pro").unwrap();
}

#[test]
fn seeded_play_requires_the_module_release_and_its_service_and_kept_classes() {
    use crate::hybrid_verify::check_play_providers;
    use crate::native_views::{release_class, Services};
    use std::fs;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path();
    let services = Services::from([("sdk.Probe".into(), vec!["sdk.First".into()])]);
    let keep = br#"["digest",["sdk.Bridge"],[]]"#;
    let release = |grants: &str| {
        let surface = r#"{"artifact_kind":"main-executable","artifact_id":"app","entries":[],"surface_digest":""}"#;
        format!(
            r#"{{"target":"android","surface":{surface},"grants":[{grants}],"implementations":{{}}}}"#
        )
    };
    let classes = |release: &str| {
        let release = release.as_bytes();
        let marker = release_class(release, None, None, Some([1; 32]), &services, Some(keep));
        std::collections::HashSet::from([
            format!("exact.android.app.{marker}"),
            "sdk.Probe".into(),
            "sdk.First".into(),
            "sdk.Bridge".into(),
        ])
    };
    let plain = release("");
    let mut dex = classes(&plain);
    fs::create_dir(dir.join("assets")).unwrap();
    fs::create_dir_all(dir.join("META-INF/services")).unwrap();
    let descriptor = dir.join("META-INF/services/sdk.Probe");
    fs::write(&descriptor, "sdk.First\n").unwrap();
    fs::write(dir.join("assets/ExactKeep.json"), keep).unwrap();
    assert!(check_play_providers(dir, &dex)
        .unwrap_err()
        .contains("without Android providers"));
    let record = dir.join("assets/ExactModules.json");
    fs::write(&record, &plain).unwrap();
    fs::write(dir.join("component-digest"), [1; 32]).unwrap();
    check_play_providers(dir, &dex).unwrap();
    let starts = [
        "exact.android.app.GeneratedLaunch",
        "exact.android.LaunchingApplication",
    ];
    let granted = release(r#"{"kind":"capability","name":"app.launch"}"#);
    for (text, wanted) in [(&plain, false), (&granted, true)] {
        fs::write(&record, text).unwrap();
        for present in [false, true] {
            let mut dex = classes(text);
            dex.extend(
                starts
                    .iter()
                    .filter(|_| present)
                    .map(|name| name.to_string()),
            );
            let result = check_play_providers(dir, &dex);
            if present == wanted {
                result.unwrap();
            } else {
                assert!(result
                    .unwrap_err()
                    .contains("modules that start with the app"));
            }
        }
    }
    fs::write(&record, &plain).unwrap();
    for name in ["sdk.First", "sdk.Probe", "sdk.Bridge"] {
        dex.remove(name);
        assert!(check_play_providers(dir, &dex).unwrap_err().contains(name));
        dex.insert(name.into());
    }
    fs::write(descriptor, "sdk.Bridge\n").unwrap();
    assert!(check_play_providers(dir, &dex)
        .unwrap_err()
        .contains("provider DEX disagrees"));
}

#[test]
fn staging_uses_the_resolved_classes_even_if_the_lock_names_the_car_library() {
    let tmp = tempfile::tempdir().unwrap();
    let android = tmp.path();
    std::fs::create_dir(android.join("SDK")).unwrap();
    std::fs::write(
        android.join("SDK/gradle.lockfile"),
        "androidx.car.app:app:1.7.0=releaseRuntimeClasspath\n",
    )
    .unwrap();
    let mut libraries = Libraries::default();
    libraries
        .link("local/one", android, &[], Some(android), 29)
        .unwrap();
    assert!(!libraries.has_car_library);
}
