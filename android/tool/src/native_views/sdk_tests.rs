use super::stage_android_native_views;
use std::fs;

fn app() -> (tempfile::TempDir, exact_plan::Plan) {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("app");
    for slug in ["one", "two"] {
        let module = root.join("modules").join(slug);
        fs::create_dir_all(module.join("android/SDK")).unwrap();
        fs::write(
            module.join("module.contract"),
            "module:\n  async read() -> string\n",
        )
        .unwrap();
        fs::write(
            module.join("android/Read.kt"),
            format!("package exact.local.{slug}\n"),
        )
        .unwrap();
        fs::write(
            module.join("android/SDK/build.gradle"),
            "plugins { id 'java-library' }\n",
        )
        .unwrap();
    }
    fs::write(root.join("app.json"), r#"{"app":{"id":"dev.exact.sdk","name":"SDK"},"packages":["local/one","local/two"],"link":["local/one","local/two"]}"#).unwrap();
    fs::write(
        root.join("app.contract"),
        r#"routes nav:
  home "/"
  open "/open" ?url: string = ""
component App:
  view:
    text "SDK"
"#,
    )
    .unwrap();
    let plan = contract::compile_path(&root.join("app.contract")).unwrap();
    (tmp, plan)
}

#[test]
fn seeded_external_sdk_requires_dependency_locks_before_gradle_runs() {
    let (tmp, plan) = app();
    let root = tmp.path().join("app");
    let out = tmp.path().join("out");
    for expected in ["gradle.lockfile", "gradle/verification-metadata.xml"] {
        let err = stage_android_native_views(&plan, &root, &out).unwrap_err();
        assert!(err.contains("local/one") && err.contains(expected), "{err}");
        assert!(!out.exists());
        fs::write(
            root.join("modules/one/android/SDK/gradle.lockfile"),
            "empty=runtimeClasspath\n",
        )
        .unwrap();
    }
}

use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::Command;

pub(super) fn run(dir: &Path, name: &str, args: &[&str]) -> Vec<u8> {
    let out = Command::new(name)
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

/// An empty class file. The names have slashes: `app/User` or `app/User extends app/Base`.
pub(super) fn class_file(name: &str) -> Vec<u8> {
    let (name, base) = name
        .split_once(" extends ")
        .unwrap_or((name, "java/lang/Object"));
    let mut class = b"\xca\xfe\xba\xbe\0\0\0\x34\0\x05".to_vec();
    for (text, index) in [(name, 1), (base, 3)] {
        class.extend([1, 0, text.len() as u8]);
        class.extend(text.as_bytes());
        class.extend([7, 0, index]);
    }
    class.extend(b"\0\x21\0\x02\0\x04");
    class.extend([0; 8]);
    class
}

fn repository(dir: &Path) {
    fs::write(
        dir.join("Leaf.java"),
        "package vendor; public class Leaf { public int code() { return 2; } }",
    )
    .unwrap();
    fs::write(
        dir.join("Scan.java"),
        "package vendor; public class Scan { public Leaf scan() { return new Leaf(); } }",
    )
    .unwrap();
    run(dir, "javac", &["-d", ".", "Leaf.java", "Scan.java"]);
    for name in ["Leaf", "Scan"] {
        run(
            dir,
            "jar",
            &[
                "cf",
                &format!("{name}.jar"),
                &format!("vendor/{name}.class"),
            ],
        );
    }
}

fn sdk(dir: &Path, slug: &str) {
    let sdk = dir.join("app/modules").join(slug).join("android/SDK");
    fs::write(
        sdk.join("settings.gradle"),
        format!("rootProject.name = '{slug}'"),
    )
    .unwrap();
    fs::write(
        sdk.join("build.gradle"),
        format!(
            r#"
plugins {{ id 'java-library' }}
repositories {{ maven {{ url = uri('repo') }} }}
dependencies {{ implementation 'example:Scan:1' }}
tasks.compileJava.doLast {{ new File('{}').append('{slug}') }}
"#,
            dir.join("compiled").display()
        ),
    )
    .unwrap();
    fs::create_dir_all(sdk.join("src/main/java/build")).unwrap();
    fs::write(sdk.join("src/main/java/build/Service.java"), format!("package {slug}.build; public class Service {{ int code() {{ return new vendor.Scan().scan().code(); }} }}")).unwrap();
    let mut verification = String::from(
        r#"<verification-metadata xmlns="https://schema.gradle.org/dependency-verification">
<configuration><verify-metadata>true</verify-metadata><verify-signatures>false</verify-signatures></configuration>
<components>"#,
    );
    for name in ["Leaf", "Scan"] {
        let path = sdk.join(format!("repo/example/{name}/1"));
        fs::create_dir_all(&path).unwrap();
        let dependency = if name == "Scan" {
            "<dependencies><dependency><groupId>example</groupId><artifactId>Leaf</artifactId><version>1</version></dependency></dependencies>"
        } else {
            ""
        };
        let pom = format!("<project><modelVersion>4.0.0</modelVersion><groupId>example</groupId><artifactId>{name}</artifactId><version>1</version>{dependency}</project>");
        verification.push_str(&format!(
            r#"<component group="example" name="{name}" version="1">"#
        ));
        let jar = fs::read(dir.join(format!("{name}.jar"))).unwrap();
        for (ext, data) in [("pom", pom.as_bytes()), ("jar", &jar[..])] {
            let file = format!("{name}-1.{ext}");
            fs::write(path.join(&file), data).unwrap();
            verification.push_str(&format!(
                r#"<artifact name="{file}"><sha256 value="{:x}"/></artifact>"#,
                Sha256::digest(data)
            ));
        }
        verification.push_str("</component>");
    }
    verification.push_str("</components></verification-metadata>");
    fs::create_dir_all(sdk.join("gradle")).unwrap();
    fs::write(sdk.join("gradle/verification-metadata.xml"), verification).unwrap();
    fs::write(
        sdk.join("gradle.lockfile"),
        "example:Leaf:1=runtimeClasspath\nexample:Scan:1=runtimeClasspath\n",
    )
    .unwrap();
}

#[test]
#[ignore = "requires a Gradle and JDK installation"]
fn seeded_gradle_verifies_transitives_and_reuses_unchanged_library_builds() {
    let (tmp, plan) = app();
    let dir = tmp.path();
    let root = dir.join("app");
    repository(dir);
    fs::create_dir_all(dir.join("META-INF/proguard")).unwrap();
    fs::write(
        dir.join("META-INF/proguard/scan.pro"),
        "-keep class vendor.Leaf",
    )
    .unwrap();
    run(
        dir,
        "jar",
        &["uf", "Scan.jar", "META-INF/proguard/scan.pro"],
    );
    for slug in ["one", "two"] {
        sdk(dir, slug);
    }
    for (iter, expected) in [("cold", "onetwo"), ("warm", "onetwo")] {
        let out = dir.join(iter);
        assert_eq!(stage_android_native_views(&plan, &root, &out).unwrap(), 2);
        assert_eq!(
            fs::read_dir(&out)
                .unwrap()
                .filter(|p| p
                    .as_ref()
                    .unwrap()
                    .path()
                    .extension()
                    .is_some_and(|s| s == "jar"))
                .count(),
            4
        );
        let inventory = inventory(&out);
        let records = inventory["artifacts"].as_array().unwrap();
        for slug in ["one", "two"] {
            let via = format!("local/{slug} -> example:Scan:1 -> example:Leaf:1");
            let leaf = records.iter().find(|a| a["via"] == via).unwrap();
            assert_eq!(leaf["module"], "example:Leaf");
            assert_eq!(leaf["version"], "1");
            assert_eq!(
                inventory["classes"][leaf["digest"].as_str().unwrap()],
                serde_json::json!(["vendor.Leaf"])
            );
        }
        let rules = inventory["rules"].as_array().unwrap();
        assert!(!rules.is_empty());
        for rule in rules {
            let scope = rule["scope"].as_array().unwrap();
            assert_eq!(scope.len(), 3);
            for key in ["example:Leaf", "example:Scan"] {
                let dep = records.iter().find(|r| r["module"] == key).unwrap();
                assert!(scope.contains(&dep["digest"]));
            }
            // The product of the module uses both. The product of the other module does not count.
            let product =
                |r: &&serde_json::Value| r["module"].is_null() && scope.contains(&r["digest"]);
            assert_eq!(records.iter().filter(product).count(), 1);
        }
        assert_eq!(fs::read_to_string(dir.join("compiled")).unwrap(), expected);
        assert!(!root.join("modules/one/android/SDK/build").exists());
        assert!(!root.join("modules/one/android/SDK/.gradle").exists());
        fs::write(
            root.join("modules/one/android/Read.kt"),
            "package exact.local.one\n// provider edit\n",
        )
        .unwrap();
    }
    // Another build of a shared library is one fault, however many classes it has.
    run(dir, "jar", &["uf", "Leaf.jar", "Leaf.java"]);
    sdk(dir, "two");
    let err = stage_android_native_views(&plan, &root, &dir.join("split")).unwrap_err();
    assert_eq!(err.lines().count(), 1, "{err}");
    assert!(err.contains("SDK pins for example:Leaf"), "{err}");
    let tampered = root.join("modules/one/android/SDK/repo/example/Leaf/1/Leaf-1.jar");
    fs::copy(dir.join("Scan.jar"), tampered).unwrap();
    let err = stage_android_native_views(&plan, &root, &dir.join("bad")).unwrap_err();
    assert!(
        err.contains("local/one") && err.contains("Leaf") && err.contains("verification"),
        "{err}"
    );
    assert!(!dir.join("bad").exists());
}

pub(super) fn resource_app() -> (tempfile::TempDir, exact_plan::Plan) {
    let (tmp, plan) = app();
    for slug in ["one", "two"] {
        fs::remove_file(
            tmp.path()
                .join(format!("app/modules/{slug}/android/SDK/build.gradle")),
        )
        .unwrap();
    }
    (tmp, plan)
}

fn aar(root: &Path, owner: &str, namespace: &str, files: &str, value: &str, extra: &str) {
    let manifest = format!(r#"<manifest package="{namespace}">{extra}</manifest>"#);
    let mut entries = vec![("AndroidManifest.xml", manifest.as_bytes(), 0)];
    entries.extend(
        files
            .split_whitespace()
            .map(|name| (name, value.as_bytes(), 0)),
    );
    fs::write(
        root.join(format!("modules/{owner}/android/widgets.aar")),
        crate::hybrid_fixture::zip(&entries, false, None),
    )
    .unwrap();
}

#[test]
fn seeded_removal_counts_each_distinct_archive_once() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let request = r#"<uses-permission xmlns:android="http://schemas.android.com/apk/res/android" android:name="example.LOCATION"/>"#;
    fs::create_dir(root.join("android")).unwrap();
    fs::write(root.join("android/AndroidManifest.xml"), r#"<manifest
        xmlns:android="http://schemas.android.com/apk/res/android"
        xmlns:tools="http://schemas.android.com/tools">
        <uses-permission android:name="example.LOCATION" tools:node="remove" tools:selector="example.map"/>
    </manifest>"#).unwrap();
    aar(&root, "one", "example.map", "R.txt", "", request);
    fs::copy(
        root.join("modules/one/android/widgets.aar"),
        root.join("modules/two/android/other.aar"),
    )
    .unwrap();
    crate::check_manifests(&plan, &root, 29).unwrap();
    let out = tmp.path().join("shared");
    stage_android_native_views(&plan, &root, &out).unwrap();
    assert!(!fs::read_to_string(out.join("AndroidManifest.xml"))
        .unwrap()
        .contains("example.LOCATION"));
    aar(&root, "one", "example.map", "R.txt", "", &request.repeat(2));
    let error = crate::check_manifests(&plan, &root, 29).unwrap_err();
    assert!(error.contains("matched 3 declarations"), "{error}");
    // Two archives can contain identical manifest bytes.
    aar(&root, "one", "example.map", "R.txt", " ", request);
    let error = crate::check_manifests(&plan, &root, 29).unwrap_err();
    assert!(error.contains("matched 2 declarations"), "{error}");
    assert_eq!(
        stage_android_native_views(&plan, &root, &tmp.path().join("ambiguous")).unwrap_err(),
        error
    );
}

#[test]
fn seeded_aar_minimum_cannot_raise_the_app_minimum() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let out = tmp.path().join("stage");
    aar(
        &root,
        "one",
        "example.widgets",
        "R.txt",
        "",
        r#"<uses-sdk xmlns:android="http://schemas.android.com/apk/res/android" android:minSdkVersion="30" android:targetSdkVersion="35"/>"#,
    );
    let error = stage_android_native_views(&plan, &root, &out).unwrap_err();
    assert!(!out.exists());
    let path = root.join("app.json");
    let mut app: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    app["host"]["android"]["minSdkVersion"] = 30.into();
    fs::write(path, app.to_string()).unwrap();
    stage_android_native_views(&plan, &root, &out).unwrap();
    let xml = fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert!(xml.contains(r#"android:minSdkVersion="30""#));
    assert!(xml.contains(r#"android:targetSdkVersion="36""#));
    assert!(!out.join("ExactNotices.txt").exists());
    for text in [
        "local/one -> widgets.aar!/AndroidManifest.xml",
        "API 30",
        "API 29",
        "host.android.minSdkVersion",
    ] {
        assert!(error.contains(text), "{error}");
    }
}

#[test]
fn seeded_resource_archives_reject_unsafe_paths_and_conflicting_namespaces() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let out = tmp.path().join("stage");
    for (file, extra, expected) in [
        ("res/../classes.dex", "", "resource path"),
        ("res/raw/classes.dex", "", "resource path"),
        (
            "res/values/one.xml",
            "<application><provider/></application>",
            "unsupported Android contribution",
        ),
    ] {
        aar(&root, "one", "example.same", file, "<resources/>", extra);
        let err = stage_android_native_views(&plan, &root, &out).unwrap_err();
        assert!(err.contains("local/one") && err.contains(expected), "{err}");
        assert!(!out.exists());
    }
    for slug in ["one", "two"] {
        aar(
            &root,
            slug,
            "example.same",
            "res/values/one.xml",
            &format!("<resources><string name=\"slot\">{slug}</string></resources>"),
            "",
        );
    }
    let err = stage_android_native_views(&plan, &root, &out).unwrap_err();
    for expected in ["local/one", "local/two", "example.same"] {
        assert!(err.contains(expected), "{err}");
    }
    assert!(!out.exists());
}

#[test]
fn seeded_the_license_texts_of_libraries_go_into_the_app_once() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let android = root.join("modules/one/android");
    let files = "third_party_licenses.json third_party_licenses.txt";
    aar(&root, "one", "example.first", files, "Leaf:\nTerms", "");
    fs::rename(android.join("widgets.aar"), android.join("common.aar")).unwrap();
    aar(&root, "one", "example.second", files, "Terms", "");
    aar(&root, "two", "example.third", files, "Leaf:\nTerms", "");
    let out = tmp.path().join("stage");
    stage_android_native_views(&plan, &root, &out).unwrap();
    assert_eq!(
        fs::read_to_string(out.join("ExactNotices.txt")).unwrap(),
        "common.aar\nLeaf:\nTerms\nwidgets.aar\nTerms\n"
    );
}

#[test]
#[ignore = "requires the Android SDK, aapt2 and javac"]
fn seeded_aapt2_links_resources_once_and_rejects_conflicting_definitions() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let out = tmp.path().join("stage");
    aar(
        &root,
        "one",
        "example.first",
        "res/values/strings.xml",
        r#"<resources><string name="title">One</string></resources>"#,
        "",
    );
    aar(
        &root,
        "two",
        "example.second",
        "res/values/strings.xml",
        r#"<resources><string name="title">Two</string></resources>"#,
        "",
    );
    let err = stage_android_native_views(&plan, &root, &out).unwrap_err();
    assert!(
        err.contains("local/one") && err.contains("local/two") && err.contains("title"),
        "{err}"
    );
    assert!(!out.exists());
    fs::copy(
        root.join("modules/one/android/widgets.aar"),
        root.join("modules/two/android/widgets.aar"),
    )
    .unwrap();
    fs::rename(
        root.join("modules/one/android/widgets.aar"),
        root.join("modules/one/android/common.aar"),
    )
    .unwrap();
    aar(
        &root,
        "one",
        "example.third",
        "res/layout/card.xml res/raw/info res/raw/registry.binarypb",
        r#"<TextView xmlns:android="http://schemas.android.com/apk/res/android" android:text="@string/title"/>"#,
        "",
    );
    stage_android_native_views(&plan, &root, &out).unwrap();
    assert!(out.join("resources.zip").is_file());
    let ids = fs::read_to_string(out.join("resource-ids.txt")).unwrap();
    assert_eq!(ids.matches("string/title").count(), 1, "{ids}");
    let files = fs::read_to_string(out.join("ExactResources.json")).unwrap();
    let inventory: serde_json::Value = serde_json::from_str(&files).unwrap();
    for file in [
        "res/layout/card.xml",
        "res/raw/info",
        "res/raw/registry.binarypb",
        "resources.arsc",
    ] {
        assert!(inventory["files"][file].is_string(), "{file}: {files}");
    }
    run(
        &out,
        "python3",
        &[
            "-I",
            "-c",
            r#"
import glob,zipfile
entries = [name for jar in glob.glob("*.jar") for name in zipfile.ZipFile(jar).namelist()]
assert "example/first/R$string.class" in entries and "example/third/R$layout.class" in entries, entries
"#,
        ],
    );

    // A newly selected SDK can renumber a symbol in an otherwise unchanged SDK.
    // Its public R constant and the final link's stable-id file must move together.
    let title_id = |stage: &std::path::Path| {
        let ids = fs::read_to_string(stage.join("resource-ids.txt")).unwrap();
        let symbol = ids
            .lines()
            .find(|row| row.contains(":string/title "))
            .unwrap();
        let id = u32::from_str_radix(symbol.split_once("0x").unwrap().1, 16).unwrap();
        let result = std::process::Command::new("javap")
            .current_dir(stage)
            .args([
                "-constants",
                "-classpath",
                "resources.jar",
                "example.first.R$string",
            ])
            .output()
            .unwrap();
        let fields = String::from_utf8(result.stdout).unwrap();
        assert!(
            result.status.success() && fields.contains(&format!("title = {id};")),
            "{fields}"
        );
        id
    };
    let old = title_id(&out);
    aar(
        &root,
        "two",
        "example.second",
        "res/values/strings.xml",
        r#"<resources><string name="alphabet">Earlier</string></resources>"#,
        "",
    );
    let shifted = tmp.path().join("shifted");
    stage_android_native_views(&plan, &root, &shifted).unwrap();
    assert_ne!(old, title_id(&shifted));
    assert_ne!(
        files,
        fs::read_to_string(shifted.join("ExactResources.json")).unwrap()
    );
}

#[test]
#[ignore = "requires the Android SDK and aapt2"]
fn seeded_aapt2_packs_one_view_filter_per_custom_scheme() {
    use super::protocol::verify;
    let temp = tempfile::tempdir().unwrap();
    let app = temp.path().join("app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("app.json"),r#"{
        "app":{"id":"dev.exact.orders","name":"Orders"},
        "protocol_handlers":[{"protocol":"orders","url":"/details?url=%s"},{"protocol":"orders+payment","url":"/pay?url=%s"}]
    }"#).unwrap();
    let plan = contract::compile(
        r#"routes nav:
  home "/":
    order "/details"
    payment "/pay"

component App:
  derive link = searchParam(top(nav), "url")
  view:
    column width="env(viewport-segment-width 0 0)":
      text link
      link href="/details" target="_blank":
        text "New order"
"#,
    )
    .unwrap();
    let out = temp.path().join("staged");
    stage_android_native_views(&plan, &app, &out).unwrap();
    let tree = linked_manifest(&out, "dev.exact.orders");
    let library = "          E: uses-library ";
    let name = crate::verify::attribute(&tree, library, "name(0x01010003)").unwrap();
    assert!(
        matches!(name.as_slice(), [value] if value.starts_with(r#""androidx.window.extensions""#))
    );
    let required = crate::verify::attribute(&tree, library, "required(0x0101028e)").unwrap();
    assert_eq!(required, ["false"]);

    let expected = exact_module_schema::local::protocol_routes(&app).unwrap();
    let check = |xml: &str| verify(xml, "exact.android.ExactActivity", expected.clone(), true);
    let with_provider = format!("{tree}          E: provider (line=40)\n");
    let (digest, host) = crate::hybrid_verify::component_tree(&with_provider);
    assert!(digest.is_some());
    check(&host).unwrap();
    assert!(check(&host.replace("orders+payment", "undeclared")).is_err());
    assert!(check(&tree.replace("ExactDocumentActivity", "ExactActivity")).is_err());
    assert!(
        check(&tree.replace("exported(0x01010010)=false", "exported(0x01010010)=true")).is_err()
    );
}

#[test]
fn seeded_runtime_shares_identical_jars_and_refuses_a_second_class_owner() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let out = tmp.path().join("stage");
    for name in ["Decoder", "Encoder"] {
        let data = class_file(&format!("vendor/{name}"));
        fs::write(root.join(format!("{name}.class")), data).unwrap();
    }
    run(
        &root,
        "python3",
        &[
            "-I",
            "-c",
            r#"
from pathlib import Path
import zipfile
decoder, encoder = Path("Decoder.class").read_bytes(), Path("Encoder.class").read_bytes()
one = Path("modules/one/android/core-3.5.3.jar")
with zipfile.ZipFile(one, "w") as jar:
    jar.writestr("vendor/Decoder.class", decoder)
    jar.writestr("vendor/Encoder.class", encoder)
with zipfile.ZipFile("modules/two/android/sdk.aar", "w") as aar:
    aar.writestr("AndroidManifest.xml", "<manifest/>")
    aar.writestr("libs/core.jar", one.read_bytes())
with zipfile.ZipFile("modules/two/android/different.jar", "w") as jar:
    jar.writestr("vendor/Decoder.class", decoder + b"other")
    jar.writestr("vendor/Encoder.class", encoder + b"other")
manifest = '''<manifest xmlns:android="http://schemas.android.com/apk/res/android">
    <application><activity android:name="vendor.Missing" android:exported="false"/></application>
</manifest>'''
Path("android").mkdir()
Path("android/AndroidManifest.xml").write_text(manifest)
with zipfile.ZipFile("modules/one/android/extra.aar", "w") as aar:
    aar.writestr("AndroidManifest.xml", manifest.replace("</manifest>",
        '<uses-permission android:name="vendor.LOCATION"/></manifest>'))
"#,
        ],
    );
    let err = stage_android_native_views(&plan, &root, &out).unwrap_err();
    for expected in [
        "vendor.LOCATION",
        "Missing Android activity vendor.Missing",
        "duplicate Android class vendor.Decoder",
        "duplicate Android class vendor.Encoder",
        "local/one",
        "core-3.5.3.jar",
        "local/two",
        "different.jar",
    ] {
        assert!(err.contains(expected), "{err}");
    }
    assert!(!out.exists());
    fs::remove_file(root.join("modules/one/android/extra.aar")).unwrap();
    fs::remove_file(root.join("modules/two/android/different.jar")).unwrap();
    stage_android_native_views(&plan, &root, &out).unwrap();
    let inventory = inventory(&out);
    let records = inventory["artifacts"].as_array().unwrap();
    let local: Vec<_> = records.iter().filter(|a| a["module"].is_null()).collect();
    assert_eq!(local.len(), 2);
    let jar = &local[0]["digest"];
    assert_eq!(local[1]["jars"]["libs/core.jar"], *jar);
    assert_eq!(
        inventory["classes"][jar.as_str().unwrap()],
        serde_json::json!(["vendor.Decoder", "vendor.Encoder"])
    );
    assert!(out.join(format!("{}.jar", jar.as_str().unwrap())).is_file());
}

fn inventory(dir: &Path) -> serde_json::Value {
    serde_json::from_slice(&fs::read(dir.join("ExactLibraries.json")).unwrap()).unwrap()
}

#[test]
#[ignore = "requires the builder's KOTLIN_STDLIB"]
fn seeded_host_kotlin_is_shared_but_cannot_be_replaced_by_a_bundled_class() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let dir = root.join("modules/one/android");
    let out = tmp.path().join("stage");
    fs::copy(
        std::env::var_os("KOTLIN_STDLIB").unwrap(),
        dir.join("runtime.jar"),
    )
    .unwrap();
    stage_android_native_views(&plan, &root, &out).unwrap();
    let inventory = inventory(&out);
    let host = &inventory["artifacts"][0];
    assert_eq!(host["module"], "org.jetbrains.kotlin:kotlin-stdlib");
    assert_eq!(host["digest"], inventory["artifacts"][1]["digest"]);
    assert!(!out
        .join(format!("{}.jar", host["digest"].as_str().unwrap()))
        .exists());

    run(
        &dir,
        "python3",
        &[
            "-I",
            "-c",
            r#"
import zipfile
with zipfile.ZipFile("runtime.jar") as src, zipfile.ZipFile("vendor.jar", "w") as jar:
    jar.writestr("kotlin/Unit.class", src.read("kotlin/Unit.class"))
"#,
        ],
    );
    let err = stage_android_native_views(&plan, &root, &tmp.path().join("bad")).unwrap_err();
    for expected in [
        "kotlin.Unit",
        "host -> KOTLIN_STDLIB",
        "local/one",
        "vendor.jar",
    ] {
        assert!(err.contains(expected), "{err}");
    }
}

#[test]
fn seeded_component_preview_must_match_the_packaged_tree() {
    use super::{check_release_class, release_class};
    use crate::hybrid_verify::component_tree;
    let tree = r#"  E: manifest (line=2)
    A: package="example.app" (Raw: "example.app")
      E: queries (line=7)
          E: package (line=8)
            A: http://schemas.android.com/apk/res/android:name(0x01010003)="example.store"
      E: permission (line=8)
        A: http://schemas.android.com/apk/res/android:name(0x01010003)="example.app.PRIVATE"
      E: application (line=9)
        A: http://schemas.android.com/apk/res/android:appComponentFactory(0x0101057a)="example.Factory"
          E: provider (line=10)
            A: http://schemas.android.com/apk/res/android:exported(0x01010010)=false
            A: http://schemas.android.com/apk/res/android:authorities(0x01010018)="example.sync"
              E: meta-data (line=11)
                A: http://schemas.android.com/apk/res/android:name(0x01010003)="example.Initializer"
          E: receiver (line=12)
            A: http://schemas.android.com/apk/res/android:permission(0x01010006)="android.permission.DUMP"
              E: intent-filter (line=13)
                  E: action (line=14)
                    A: http://schemas.android.com/apk/res/android:name(0x01010003)="example.INSTALL"
"#;
    assert!(component_tree("      E: permission (line=2)\n").0.is_some());
    let (digest, host) = component_tree(tree);
    assert!(
        host.contains("example.store")
            && !host.contains("example.sync")
            && !host.contains("PRIVATE"),
        "{host}"
    );
    let marker = release_class(b"app", None, None, digest, &Default::default(), None);
    let classes = [format!("exact.android.app.{marker}")].into();
    let verify = |xml: &str| {
        check_release_class(
            &classes,
            Some(b"app"),
            None,
            None,
            component_tree(xml).0,
            &Default::default(),
            None,
        )
    };
    verify(tree).unwrap();
    verify(&tree.replace("line=10", "line=11")).unwrap();
    assert!(verify("").is_err());
    for field in [
        "example.app",
        "false",
        "example.sync",
        "Initializer",
        "DUMP",
        "INSTALL",
        "example.store",
        "PRIVATE",
        "Factory",
    ] {
        assert!(verify(&tree.replace(field, "changed")).is_err(), "{field}");
    }
}

#[test]
#[ignore = "requires the Android SDK and aapt2"]
fn seeded_aapt2_component_preview_uses_the_final_package_and_approved_rtl() {
    use crate::hybrid_fixture::zip;
    use crate::hybrid_verify::{component_tree, normalize_package};
    let package = normalize_package(&std::env::var("EXACT_ANDROID_PACKAGE").unwrap()).unwrap();
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let out = tmp.path().join("stage");
    let approval = root.join("android/AndroidManifest.xml");
    fs::create_dir(root.join("android")).unwrap();
    let xml = r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
        <permission android:name="${applicationId}.PRIVATE" android:protectionLevel="signature"/>
        <application android:supportsRtl="true" android:appComponentFactory="sdk.Init">
          <provider android:name="androidx.startup.InitializationProvider" android:exported="false"
            android:authorities="${applicationId}.sync">
            <meta-data android:name="sdk.Init" android:value="androidx.startup"/>
            <meta-data android:name="sdk.mode" android:value="local"/>
          </provider>
          <activity android:name="sdk.Callback" android:exported="true">
            <intent-filter><action android:name="android.intent.action.VIEW"/>
            <data android:scheme="https" android:host="${applicationId}.login"/></intent-filter>
          </activity>
        </application></manifest>"#;
    let jar = component_jar(tmp.path(), "public");
    let library = |text: &str| {
        let aar = zip(
            &[
                ("AndroidManifest.xml", text.as_bytes(), 0),
                ("classes.jar", &jar, 0),
            ],
            false,
            None,
        );
        fs::write(root.join("modules/one/android/auth.aar"), aar).unwrap();
        fs::write(&approval, text).unwrap();
    };
    library(xml);
    fs::write(&approval, xml.replace(r#" android:supportsRtl="true""#, "")).unwrap();
    let error = crate::check_manifests(&plan, &root, 29).unwrap_err();
    assert!(error.contains("supportsRtl"), "{error}");

    let duplicate = format!(
        r#"<provider android:name="sdk.Init" android:authorities="{package}.sync" android:exported="false"/>"#
    );
    library(&xml.replace("</application>", &format!("{duplicate}</application>")));
    let error = stage_android_native_views(&plan, &root, &out).unwrap_err();
    assert!(
        error.contains(&format!("Duplicate provider authority {package}.sync")),
        "{error}"
    );

    library(xml);
    stage_android_native_views(&plan, &root, &out).unwrap();
    let keep = fs::read_to_string(out.join("activities.pro")).unwrap();
    assert!(!keep.contains("sdk.mode"));
    for class in [
        "androidx.startup.InitializationProvider",
        "sdk.Init",
        "sdk.Callback",
    ] {
        assert!(keep.contains(&format!("-keep class {class} {{ public <init>(); }}")));
    }
    let manifest = fs::read_to_string(out.join("AndroidManifest.xml")).unwrap();
    assert!(manifest.contains(r#"android:supportsRtl="true""#));
    assert!(manifest.contains(&format!(r#"android:authorities="{package}.sync""#)));
    assert!(manifest.contains(&format!(r#"android:host="{package}.login""#)));
    assert_eq!(manifest.matches(&format!("{package}.PRIVATE")).count(), 2);
    assert!(manifest.contains(r#"android:appComponentFactory="sdk.Init""#));
    let tree = linked_manifest(&out, &package);
    let (digest, _) = component_tree(&tree);
    assert!(digest.is_some());
    let release = fs::read(out.join("ExactModules.json")).unwrap();
    let expected = super::release_class(&release, None, None, digest, &Default::default(), None);
    assert!(fs::read_to_string(out.join("release.kt"))
        .unwrap()
        .contains(&expected));
}

const RECORDER: &str = r#"<service android:name="exact.local.one.Recorder$Service" android:exported="false" android:foregroundServiceType="location|mediaPlayback" android:stopWithTask="false">"#;

/// Write the manifest of module one and the one of the app.
fn declare_service(root: &Path, module: &str, app: &str) {
    for (file, service) in [("modules/one/android", module), ("android", app)] {
        let xml = format!(
            r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><application>{service}</service></application></manifest>"#
        );
        fs::create_dir_all(root.join(file)).unwrap();
        fs::write(root.join(file).join("AndroidManifest.xml"), xml).unwrap();
    }
}

#[test]
fn seeded_a_module_declares_a_service_that_the_app_approves() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let check = |module: &str, app: &str| {
        declare_service(&root, module, app);
        crate::check_manifests(&plan, &root, 29)
    };
    check(RECORDER, RECORDER).unwrap();
    for approved in [
        RECORDER.replace("location|", ""),
        RECORDER.replace("Recorder$", "Player$"),
    ] {
        let error = check(RECORDER, &approved).unwrap_err();
        // The refusal prints the element and the manifest that asks for it.
        assert!(error.contains(RECORDER), "{error}");
        assert!(
            error.contains("modules/one/android/AndroidManifest.xml"),
            "{error}"
        );
    }
    // A module cannot declare a service of another module, or be vague about its own.
    for (value, changed) in [
        ("local.one", "local.two"),
        ("one.Recorder", "onerous.Recorder"),
        ("location|", "|"),
        ("location|", "${kind}|"),
        (r#"exported="false""#, r#"exported="true""#),
    ] {
        let service = RECORDER.replace(value, changed);
        let error = check(&service, &service).unwrap_err();
        assert!(
            error.contains("local/one -> AndroidManifest.xml"),
            "{error}"
        );
    }
}

#[test]
#[ignore = "requires the Android SDK and aapt2"]
fn seeded_the_build_creates_the_service_of_a_module() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let package = crate::hybrid_verify::normalize_package("dev.exact.sdk").unwrap();
    declare_service(&root, RECORDER, RECORDER);
    let out = tmp.path().join("stage");
    stage_android_native_views(&plan, &root, &out).unwrap();
    let tree = linked_manifest(&out, &package);
    assert!(
        tree.contains("foregroundServiceType(0x01010599)=0x0000000a"),
        "{tree}"
    );
    let source = fs::read_to_string(out.join("release.kt")).unwrap();
    let created = "listOf<android.app.Service>(`exact`.`local`.`one`.`Recorder`.`Service`())";
    assert!(source.contains(created), "{source}");
    let keep = fs::read_to_string(out.join("activities.pro")).unwrap();
    assert!(keep.contains("-keep class exact.local.one.Recorder$Service "));
}

fn linked_manifest(out: &Path, package: &str) -> String {
    let file = out.join("AndroidManifest.xml");
    let xml = fs::read_to_string(&file).unwrap();
    fs::write(file, xml.replace("EXACT_PACKAGE", package)).unwrap();
    let aapt = std::env::var("EXACT_AAPT2").unwrap();
    let jar = std::env::var("EXACT_ANDROID_JAR").unwrap();
    run(
        out,
        &aapt,
        &[
            "link",
            "-I",
            &jar,
            "--manifest",
            "AndroidManifest.xml",
            "-o",
            "app.apk",
        ],
    );
    let dump = run(
        out,
        &aapt,
        &[
            "dump",
            "xmltree",
            "app.apk",
            "--file",
            "AndroidManifest.xml",
        ],
    );
    String::from_utf8(dump).unwrap()
}

fn approve_library(root: &Path, components: &str, jar: &[u8]) {
    let xml = format!(
        r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android">
        <application>{components}</application></manifest>"#
    );
    fs::create_dir_all(root.join("android")).unwrap();
    fs::write(root.join("android/AndroidManifest.xml"), &xml).unwrap();
    let aar = crate::hybrid_fixture::zip(
        &[
            ("AndroidManifest.xml", xml.as_bytes(), 0),
            ("classes.jar", jar, 0),
        ],
        false,
        None,
    );
    fs::write(root.join("modules/one/android/auth.aar"), aar).unwrap();
}

#[test]
fn seeded_startup_reference_cannot_hide_an_initializer() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    approve_library(
        &root,
        r#"<provider android:name="androidx.startup.InitializationProvider"
        android:authorities="${applicationId}.startup" android:exported="false">
        <meta-data android:name="sdk.Init" android:value="@string/androidx_startup"/>
    </provider>"#,
        &[],
    );
    let error = crate::check_manifests(&plan, &root, 29).unwrap_err();
    for text in [
        "local/one -> auth.aar",
        "sdk.Init",
        "@string/androidx_startup",
        "write the literal value",
    ] {
        assert!(error.contains(text), "{error}");
    }
}

#[test]
fn seeded_callback_cannot_take_an_app_protocol() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let path = root.join("app.json");
    let mut app: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    app["protocol_handlers"] = serde_json::json!([{"protocol":"Clerk","url":"/open?url=%s"}]);
    fs::write(path, app.to_string()).unwrap();
    let callback = r#"<activity android:name="sdk.Callback" android:exported="true">
        <intent-filter><action android:name="android.intent.action.VIEW"/>
        <category android:name="android.intent.category.DEFAULT"/>
        <category android:name="android.intent.category.BROWSABLE"/>
        <data android:scheme="clerk" android:host="${applicationId}.callback"/></intent-filter>
    </activity>"#;
    approve_library(&root, &callback.replace("clerk", "other"), &[]);
    crate::check_manifests(&plan, &root, 29).unwrap();
    approve_library(&root, callback, &[]);
    let error = crate::check_manifests(&plan, &root, 29).unwrap_err();
    for text in ["sdk.Callback", "protocol_handlers", "clerk"] {
        assert!(error.contains(text), "{error}");
    }
}

#[test]
fn seeded_preflight_resolves_provider_authorities() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    approve_library(
        &root,
        r#"
        <provider android:name="sdk.Sync" android:exported="false" android:authorities="${applicationId}.sync"/>
        <provider android:name="sdk.Other" android:exported="false" android:authorities="dev.exact.sdk.sync"/>"#,
        &[],
    );
    let error = crate::check_manifests(&plan, &root, 29).unwrap_err();
    assert!(
        error.contains("Duplicate provider authority dev.exact.sdk.sync"),
        "{error}"
    );
    let path = root.join("app.json");
    let mut app: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    app["host"]["android"]["applicationId"] = "dev.exact.other".into();
    fs::write(path, app.to_string()).unwrap();
    crate::check_manifests(&plan, &root, 29).unwrap();
}

fn component_jar(dir: &Path, init_access: &str) -> Vec<u8> {
    for (name, package, body) in [
        ("InitializationProvider", "androidx.startup", ""),
        ("Callback", "sdk", ""),
        (
            "Sync",
            "sdk",
            "public Sync(int x) {} public void start() {}",
        ),
        ("Install", "sdk", "private Install() {}"),
        ("Hidden", "sdk", "private Hidden() {}"),
        ("Init", "sdk", &format!("{init_access} Init() {{}}")),
    ] {
        fs::write(
            dir.join(format!("{name}.java")),
            format!("package {package}; public class {name} {{ {body} }}"),
        )
        .unwrap();
    }
    run(
        dir,
        "javac",
        &[
            "-d",
            ".",
            "Sync.java",
            "Install.java",
            "Hidden.java",
            "Init.java",
            "InitializationProvider.java",
            "Callback.java",
        ],
    );
    run(dir, "jar", &["cf", "classes.jar", "sdk", "androidx"]);
    fs::read(dir.join("classes.jar")).unwrap()
}

#[test]
#[ignore = "requires a JDK"]
fn seeded_components_require_public_no_argument_constructors() {
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let dir = tmp.path();
    approve_library(
        &root,
        r#"
        <provider android:name="sdk.Sync" android:exported="false" android:authorities="sdk.sync"/>
        <receiver android:name="sdk.Install" android:exported="false" android:permission="android.permission.DUMP"/>
        <provider android:name="androidx.startup.InitializationProvider"
            android:authorities="sdk.startup" android:exported="false">
            <meta-data android:name="sdk.Init" android:value="androidx.startup"/>
        </provider>"#,
        &component_jar(dir, "protected"),
    );
    let services: [(&str, &[u8], u16); 1] = [("META-INF/services/sdk.Callback", b"sdk.Hidden", 0)];
    fs::write(
        root.join("modules/one/android/services.jar"),
        crate::hybrid_fixture::zip(&services, false, None),
    )
    .unwrap();
    let error = stage_android_native_views(&plan, &root, &dir.join("out")).unwrap_err();
    for name in ["sdk.Sync", "sdk.Install", "sdk.Init", "sdk.Hidden"] {
        assert!(
            error
                .lines()
                .any(|s| s.contains(name) && s.contains("public no-argument constructor")),
            "{error}"
        );
    }
    assert!(!error.contains("InitializationProvider"), "{error}");
}

#[test]
#[ignore = "requires the Android SDK and aapt2"]
fn playback_permissions_have_one_owner() {
    use crate::hybrid_verify::component_tree;
    let (tmp, plan) = resource_app();
    let root = tmp.path().join("app");
    let app = root.join("app.json");
    let mut config: serde_json::Value = serde_json::from_slice(&fs::read(&app).unwrap()).unwrap();
    let permission = "android.permission.FOREGROUND_SERVICE";
    config["android"] = serde_json::json!({"permissions": [permission]});
    config["audio_session"] = "playback".into();
    fs::write(app, config.to_string()).unwrap();
    fs::write(
        root.join("modules/one/android/AndroidManifest.xml"),
        format!(r#"<manifest xmlns:android="http://schemas.android.com/apk/res/android"><uses-permission android:name="{permission}"/></manifest>"#),
    ).unwrap();
    let preview = |plan: &exact_plan::Plan, name: &str| {
        let out = tmp.path().join(name);
        stage_android_native_views(plan, &root, &out).unwrap();
        let tree = linked_manifest(&out, &crate::hybrid_verify::build_package().unwrap());
        let (digest, _) = component_tree(&tree);
        let release = fs::read(out.join("ExactModules.json")).unwrap();
        let expected =
            super::release_class(&release, None, None, digest, &Default::default(), None);
        (
            tree.contains(permission),
            fs::read_to_string(out.join("release.kt"))
                .unwrap()
                .contains(&expected),
        )
    };
    let provider = preview(&plan, "provider");
    let path = root.join("app.contract");
    let story = fs::read_to_string(&path).unwrap().replace(
        "text \"SDK\"",
        r#"video "assets/clip.mp4" audiovisualBackgroundPlaybackPolicy="continuesIfPossible""#,
    );
    fs::write(&path, story).unwrap();
    let shared = preview(&contract::compile_path(&path).unwrap(), "shared");
    // The host adds both permissions after the preview when the video can continue.
    assert_eq!(
        [provider, shared],
        [(true, true), (false, true)],
        "(permission in preview, matching release class)"
    );
}
