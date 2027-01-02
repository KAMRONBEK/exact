//! Seeded tests for every repaired flaw in `kotlin_maven` (LLP 1279 D6).

use super::*;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

fn write_pom_and_jar(repo: &Path, g: &str, a: &str, v: &str, pom_xml: &str, jar_bytes: &[u8]) {
    let dir = repo.join(g.replace('.', "/")).join(a).join(v);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("{a}-{v}.pom")), pom_xml).unwrap();
    fs::write(dir.join(format!("{a}-{v}.jar")), jar_bytes).unwrap();
}

#[test]
fn seeded_version_ordering_prerelease_loses_to_release() {
    use std::cmp::Ordering::*;
    assert_eq!(cmp_maven_version("1.0-alpha", "1.0"), Less);
    assert_eq!(cmp_maven_version("1.0-alpha", "1.0-beta"), Less);
    assert_eq!(cmp_maven_version("1.0-beta", "1.0-rc.1"), Less);
    assert_eq!(cmp_maven_version("1.0-rc.1", "1.0"), Less);
    assert_eq!(cmp_maven_version("1.0-alpha-2", "1.0-alpha-10"), Less);
    assert_eq!(cmp_maven_version("1.0.0", "1.0"), Equal);
    assert_eq!(cmp_maven_version("2.8.5-rc01", "2.8.5"), Less);
    assert_eq!(cmp_maven_version("1.0-sp1", "1.0"), Greater);

    // Graph test: A pulls C:1.0-alpha and B pulls C:1.0 -> C:1.0 must win (never 1.0-alpha).
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    write_pom_and_jar(
        &repo,
        "dev.test",
        "c",
        "1.0-alpha",
        "<project><groupId>dev.test</groupId><artifactId>c</artifactId><version>1.0-alpha</version></project>",
        b"alpha-jar",
    );
    write_pom_and_jar(
        &repo,
        "dev.test",
        "c",
        "1.0",
        "<project><groupId>dev.test</groupId><artifactId>c</artifactId><version>1.0</version></project>",
        b"release-jar",
    );
    write_pom_and_jar(
        &repo,
        "dev.test",
        "a",
        "1.0",
        r#"<project><groupId>dev.test</groupId><artifactId>a</artifactId><version>1.0</version>
<dependencies><dependency><groupId>dev.test</groupId><artifactId>c</artifactId><version>1.0-alpha</version></dependency></dependencies></project>"#,
        b"a-jar",
    );
    write_pom_and_jar(
        &repo,
        "dev.test",
        "b",
        "1.0",
        r#"<project><groupId>dev.test</groupId><artifactId>b</artifactId><version>1.0</version>
<dependencies><dependency><groupId>dev.test</groupId><artifactId>c</artifactId><version>1.0</version></dependency></dependencies></project>"#,
        b"b-jar",
    );
    let repos = vec![format!("file://{}", repo.display())];
    let resolved = resolve_maven_graph(
        &["dev.test:a:1.0".into(), "dev.test:b:1.0".into()],
        &repos,
        &dir.path().join("cache"),
        GradleTarget::Android,
    )
    .unwrap();
    let coords: Vec<&str> = resolved.iter().map(|r| r.coordinate.as_str()).collect();
    assert!(coords.contains(&"dev.test:c:1.0"), "{coords:?}");
    assert!(!coords.contains(&"dev.test:c:1.0-alpha"), "{coords:?}");
}

#[test]
fn seeded_version_ranges_resolve_via_maven_metadata_and_exact_brackets() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    for v in ["0.9", "1.2", "1.5", "2.0"] {
        write_pom_and_jar(
            &repo,
            "dev.test",
            "ranged",
            v,
            &format!("<project><groupId>dev.test</groupId><artifactId>ranged</artifactId><version>{v}</version></project>"),
            v.as_bytes(),
        );
    }
    fs::write(
        repo.join("dev/test/ranged/maven-metadata.xml"),
        r#"<metadata><groupId>dev.test</groupId><artifactId>ranged</artifactId>
<versioning><versions>
  <version>0.9</version><version>1.2</version><version>1.5</version><version>2.0</version>
</versions></versioning></metadata>"#,
    )
    .unwrap();
    write_pom_and_jar(
        &repo,
        "dev.test",
        "pinned",
        "1.2.3",
        "<project><groupId>dev.test</groupId><artifactId>pinned</artifactId><version>1.2.3</version></project>",
        b"pinned",
    );
    write_pom_and_jar(
        &repo,
        "dev.test",
        "consumer",
        "1.0",
        r#"<project><groupId>dev.test</groupId><artifactId>consumer</artifactId><version>1.0</version>
<dependencies>
  <dependency><groupId>dev.test</groupId><artifactId>ranged</artifactId><version>[1.0,2.0)</version></dependency>
  <dependency><groupId>dev.test</groupId><artifactId>pinned</artifactId><version>[1.2.3]</version></dependency>
</dependencies></project>"#,
        b"consumer",
    );

    let repos = vec![format!("file://{}", repo.display())];
    let resolved = resolve_maven_graph(
        &["dev.test:consumer:1.0".into()],
        &repos,
        &dir.path().join("cache"),
        GradleTarget::Android,
    )
    .unwrap();
    let coords: Vec<&str> = resolved.iter().map(|r| r.coordinate.as_str()).collect();
    assert!(coords.contains(&"dev.test:ranged:1.5"), "{coords:?}");
    assert!(coords.contains(&"dev.test:pinned:1.2.3"), "{coords:?}");
}

#[test]
fn seeded_cached_pom_credits_second_http_repository_not_first() {
    fn spawn_http_repo(files: BTreeMap<String, Vec<u8>>) -> (String, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = thread::spawn(move || {
            listener.set_nonblocking(false).unwrap();
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buf = [0u8; 2048];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let first = req.lines().next().unwrap_or("");
                let mut parts = first.split_whitespace();
                let method = parts.next().unwrap_or("GET");
                let path = parts.next().unwrap_or("/");
                if path == "/__stop" {
                    let _ = stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
                    break;
                }
                if let Some(body) = files.get(path) {
                    let hdr = format!(
                        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = stream.write_all(hdr.as_bytes());
                    if method != "HEAD" {
                        let _ = stream.write_all(body);
                    }
                } else {
                    let _ = stream.write_all(
                        b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                }
            }
        });
        (format!("http://{addr}"), handle)
    }

    let (repo1_url, h1) = spawn_http_repo(BTreeMap::new());
    let mut repo2_files = BTreeMap::new();
    repo2_files.insert(
        "/dev/test/second/1.0/second-1.0.pom".into(),
        b"<project><groupId>dev.test</groupId><artifactId>second</artifactId><version>1.0</version></project>".to_vec(),
    );
    repo2_files.insert(
        "/dev/test/second/1.0/second-1.0.jar".into(),
        b"second-jar-bytes".to_vec(),
    );
    let (repo2_url, h2) = spawn_http_repo(repo2_files);

    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let repos = vec![repo1_url.clone(), repo2_url.clone()];

    // Pass 1: populates cache from repo2.
    let first = resolve_maven_graph(
        &["dev.test:second:1.0".into()],
        &repos,
        &cache,
        GradleTarget::Android,
    )
    .unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].repository, repo2_url);
    assert!(first[0].url.starts_with(&repo2_url), "{}", first[0].url);

    // Pass 2: POM is already in cache -> MUST still credit repo2, NEVER repo1!
    let second = resolve_maven_graph(
        &["dev.test:second:1.0".into()],
        &repos,
        &cache,
        GradleTarget::Android,
    )
    .unwrap();
    assert_eq!(second.len(), 1);
    assert_eq!(second[0].repository, repo2_url);
    assert!(second[0].url.starts_with(&repo2_url), "{}", second[0].url);

    // Pass 3: even if the `.repo` sidecar was absent (legacy cache), probe finds repo2!
    let _ = fs::remove_file(cache.join("dev/test/second/1.0/second-1.0.pom.repo"));
    let third = resolve_maven_graph(
        &["dev.test:second:1.0".into()],
        &repos,
        &cache,
        GradleTarget::Android,
    )
    .unwrap();
    assert_eq!(third[0].repository, repo2_url);

    let _ = fetch_url_bytes(&format!("{repo1_url}/__stop"));
    let _ = fetch_url_bytes(&format!("{repo2_url}/__stop"));
    let _ = h1.join();
    let _ = h2.join();
}

#[test]
fn seeded_unfetchable_parent_or_bom_fails_loudly() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    write_pom_and_jar(
        &repo,
        "dev.test",
        "bad-parent",
        "1.0",
        r#"<project>
  <parent><groupId>dev.test</groupId><artifactId>missing-parent</artifactId><version>9.9</version></parent>
  <groupId>dev.test</groupId><artifactId>bad-parent</artifactId><version>1.0</version>
</project>"#,
        b"x",
    );
    write_pom_and_jar(
        &repo,
        "dev.test",
        "bad-bom",
        "1.0",
        r#"<project>
  <groupId>dev.test</groupId><artifactId>bad-bom</artifactId><version>1.0</version>
  <dependencyManagement><dependencies>
    <dependency><groupId>dev.test</groupId><artifactId>missing-bom</artifactId><version>8.8</version><type>pom</type><scope>import</scope></dependency>
  </dependencies></dependencyManagement>
</project>"#,
        b"x",
    );
    let repos = vec![format!("file://{}", repo.display())];
    let err_parent = resolve_maven_graph(
        &["dev.test:bad-parent:1.0".into()],
        &repos,
        &dir.path().join("c1"),
        GradleTarget::Android,
    )
    .unwrap_err();
    assert!(
        err_parent.contains("missing-parent"),
        "expected loud parent error, got: {err_parent}"
    );
    let err_bom = resolve_maven_graph(
        &["dev.test:bad-bom:1.0".into()],
        &repos,
        &dir.path().join("c2"),
        GradleTarget::Android,
    )
    .unwrap_err();
    assert!(
        err_bom.contains("missing-bom"),
        "expected loud BOM error, got: {err_bom}"
    );
}

#[test]
fn seeded_path_traversal_in_pom_or_module_coords_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    let cache = dir.path().join("cache");
    let sentinel = dir.path().join("escaped.jar");
    write_pom_and_jar(
        &repo,
        "dev.test",
        "evil-dep",
        "1.0",
        r#"<project><groupId>dev.test</groupId><artifactId>evil-dep</artifactId><version>1.0</version>
<dependencies>
  <dependency><groupId>dev.test</groupId><artifactId>../../escaped</artifactId><version>1.0</version></dependency>
</dependencies></project>"#,
        b"x",
    );
    write_pom_and_jar(
        &repo,
        "dev.test",
        "evil-parent",
        "1.0",
        r#"<project>
  <parent><groupId>dev.test</groupId><artifactId>p</artifactId><version>../../escaped</version></parent>
  <groupId>dev.test</groupId><artifactId>evil-parent</artifactId><version>1.0</version>
</project>"#,
        b"x",
    );
    // `.module` with path-traversal `url`.
    let mod_dir = repo.join("dev/test/evil-mod/1.0");
    fs::create_dir_all(&mod_dir).unwrap();
    fs::write(
        mod_dir.join("evil-mod-1.0.module"),
        r#"{
  "formatVersion": "1.1",
  "variants": [{
    "name": "runtimeElements",
    "attributes": {"org.gradle.usage": "java-runtime"},
    "files": [{"name": "ok.jar", "url": "../../../../escaped.jar"}]
  }]
}"#,
    )
    .unwrap();

    let repos = vec![format!("file://{}", repo.display())];
    for coord in [
        "dev.test:evil-dep:1.0",
        "dev.test:evil-parent:1.0",
        "dev.test:evil-mod:1.0",
    ] {
        let err = resolve_maven_graph(&[coord.into()], &repos, &cache, GradleTarget::Android)
            .unwrap_err();
        assert!(err.contains("unsafe Maven"), "{coord}: {err}");
        assert!(!sentinel.exists(), "must never write outside cache");
    }
}

#[test]
fn seeded_gradle_module_metadata_selects_android_vs_jvm_variant_and_follows_available_at() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");

    // Umbrella KMP package: `<packaging>pom</packaging>`, variants exist ONLY in `.module`.
    let kmp_dir = repo.join("dev/test/kmp/1.0");
    fs::create_dir_all(&kmp_dir).unwrap();
    fs::write(
        kmp_dir.join("kmp-1.0.pom"),
        "<!-- do_not_remove: published-with-gradle-metadata -->\n<project><groupId>dev.test</groupId><artifactId>kmp</artifactId><version>1.0</version><packaging>pom</packaging></project>",
    )
    .unwrap();
    fs::write(
        kmp_dir.join("kmp-1.0.module"),
        r#"{
  "formatVersion": "1.1",
  "variants": [
    {
      "name": "androidRuntimeElements",
      "attributes": {
        "org.gradle.usage": "java-runtime",
        "org.gradle.jvm.environment": "android",
        "org.gradle.libraryelements": "aar"
      },
      "available-at": {"url": "../../kmp-android/1.0/kmp-android-1.0.module", "group": "dev.test", "module": "kmp-android", "version": "1.0"}
    },
    {
      "name": "jvmRuntimeElements",
      "attributes": {
        "org.gradle.usage": "java-runtime",
        "org.gradle.jvm.environment": "standard-jvm",
        "org.gradle.libraryelements": "jar"
      },
      "available-at": {"url": "../../kmp-jvm/1.0/kmp-jvm-1.0.module", "group": "dev.test", "module": "kmp-jvm", "version": "1.0"}
    }
  ]
}"#,
    )
    .unwrap();

    let aar_bytes = b"android-aar-payload";
    let aar_sha = sha256_hex(aar_bytes);
    let and_dir = repo.join("dev/test/kmp-android/1.0");
    fs::create_dir_all(&and_dir).unwrap();
    fs::write(and_dir.join("kmp-android-1.0.aar"), aar_bytes).unwrap();
    fs::write(
        and_dir.join("kmp-android-1.0.module"),
        format!(
            r#"{{
  "formatVersion": "1.1",
  "variants": [{{
    "name": "releaseRuntimeElements",
    "attributes": {{"org.gradle.usage": "java-runtime", "org.gradle.jvm.environment": "android", "org.gradle.libraryelements": "aar"}},
    "files": [{{"name": "kmp-android-1.0.aar", "url": "kmp-android-1.0.aar", "sha256": "{aar_sha}"}}]
  }}]
}}"#
        ),
    )
    .unwrap();

    let jar_bytes = b"jvm-jar-payload";
    let jar_sha = sha256_hex(jar_bytes);
    let jvm_dir = repo.join("dev/test/kmp-jvm/1.0");
    fs::create_dir_all(&jvm_dir).unwrap();
    fs::write(jvm_dir.join("kmp-jvm-1.0.jar"), jar_bytes).unwrap();
    fs::write(
        jvm_dir.join("kmp-jvm-1.0.module"),
        format!(
            r#"{{
  "formatVersion": "1.1",
  "variants": [{{
    "name": "runtimeElements",
    "attributes": {{"org.gradle.usage": "java-runtime", "org.gradle.jvm.environment": "standard-jvm", "org.gradle.libraryelements": "jar"}},
    "files": [{{"name": "kmp-jvm-1.0.jar", "url": "kmp-jvm-1.0.jar", "sha256": "{jar_sha}"}}]
  }}]
}}"#
        ),
    )
    .unwrap();

    let repos = vec![format!("file://{}", repo.display())];
    let and_res = resolve_maven_graph(
        &["dev.test:kmp:1.0".into()],
        &repos,
        &dir.path().join("c-and"),
        GradleTarget::Android,
    )
    .unwrap();
    assert_eq!(and_res.len(), 1);
    assert_eq!(and_res[0].coordinate, "dev.test:kmp-android:1.0");
    assert_eq!(and_res[0].packaging, "aar");

    let jvm_res = resolve_maven_graph(
        &["dev.test:kmp:1.0".into()],
        &repos,
        &dir.path().join("c-jvm"),
        GradleTarget::Jvm,
    )
    .unwrap();
    assert_eq!(jvm_res.len(), 1);
    assert_eq!(jvm_res[0].coordinate, "dev.test:kmp-jvm:1.0");
    assert_eq!(jvm_res[0].packaging, "jar");
}

#[test]
fn seeded_losing_version_transitive_dependencies_are_pruned() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");

    // `ghost:1.0` is ONLY depended on by losing `shared:1.0`.
    write_pom_and_jar(
        &repo,
        "dev.test",
        "ghost",
        "1.0",
        "<project><groupId>dev.test</groupId><artifactId>ghost</artifactId><version>1.0</version></project>",
        b"ghost",
    );
    // `live:1.0` is depended on by winning `shared:2.0`.
    write_pom_and_jar(
        &repo,
        "dev.test",
        "live",
        "1.0",
        "<project><groupId>dev.test</groupId><artifactId>live</artifactId><version>1.0</version></project>",
        b"live",
    );
    write_pom_and_jar(
        &repo,
        "dev.test",
        "shared",
        "1.0",
        r#"<project><groupId>dev.test</groupId><artifactId>shared</artifactId><version>1.0</version>
<dependencies><dependency><groupId>dev.test</groupId><artifactId>ghost</artifactId><version>1.0</version></dependency></dependencies></project>"#,
        b"shared1",
    );
    write_pom_and_jar(
        &repo,
        "dev.test",
        "shared",
        "2.0",
        r#"<project><groupId>dev.test</groupId><artifactId>shared</artifactId><version>2.0</version>
<dependencies><dependency><groupId>dev.test</groupId><artifactId>live</artifactId><version>1.0</version></dependency></dependencies></project>"#,
        b"shared2",
    );
    write_pom_and_jar(
        &repo,
        "dev.test",
        "root-a",
        "1.0",
        r#"<project><groupId>dev.test</groupId><artifactId>root-a</artifactId><version>1.0</version>
<dependencies><dependency><groupId>dev.test</groupId><artifactId>shared</artifactId><version>1.0</version></dependency></dependencies></project>"#,
        b"ra",
    );
    write_pom_and_jar(
        &repo,
        "dev.test",
        "root-b",
        "1.0",
        r#"<project><groupId>dev.test</groupId><artifactId>root-b</artifactId><version>1.0</version>
<dependencies><dependency><groupId>dev.test</groupId><artifactId>shared</artifactId><version>2.0</version></dependency></dependencies></project>"#,
        b"rb",
    );

    let repos = vec![format!("file://{}", repo.display())];
    let resolved = resolve_maven_graph(
        &["dev.test:root-a:1.0".into(), "dev.test:root-b:1.0".into()],
        &repos,
        &dir.path().join("cache"),
        GradleTarget::Android,
    )
    .unwrap();
    let coords: Vec<&str> = resolved.iter().map(|r| r.coordinate.as_str()).collect();
    assert!(coords.contains(&"dev.test:shared:2.0"), "{coords:?}");
    assert!(coords.contains(&"dev.test:live:1.0"), "{coords:?}");
    assert!(!coords.contains(&"dev.test:shared:1.0"), "{coords:?}");
    assert!(
        !coords.contains(&"dev.test:ghost:1.0"),
        "losing version's transitive dep must be pruned: {coords:?}"
    );
}

#[test]
fn aar_ingestion_preserves_manifest_res_assets_services_r8_rules_and_jni() {
    let Ok(java_home) = std::env::var("EXACT_JAVA_HOME").or_else(|_| std::env::var("JAVA_HOME"))
    else {
        return;
    };
    let jar_tool = PathBuf::from(&java_home).join("bin/jar");
    if !jar_tool.is_file() {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let cls_src = dir.path().join("cls_src");
    fs::create_dir_all(cls_src.join("META-INF/com.android.tools/r8-from-1.6.0")).unwrap();
    fs::create_dir_all(cls_src.join("META-INF/services")).unwrap();
    fs::write(
        cls_src.join("META-INF/com.android.tools/r8-from-1.6.0/keep.pro"),
        "-keep class dev.test.Foo { *; }\n",
    )
    .unwrap();
    fs::write(
        cls_src.join("META-INF/services/dev.test.Spi"),
        "dev.test.SpiImpl # first",
    )
    .unwrap();
    let aar_src = dir.path().join("aar_src");
    fs::create_dir_all(aar_src.join("res/values")).unwrap();
    fs::create_dir_all(aar_src.join("assets/models")).unwrap();
    fs::create_dir_all(aar_src.join("jni/arm64-v8a")).unwrap();
    let classes_jar = aar_src.join("classes.jar");
    assert!(Command::new(&jar_tool)
        .args([
            "cf",
            classes_jar.to_str().unwrap(),
            "-C",
            cls_src.to_str().unwrap(),
            "."
        ])
        .status()
        .unwrap()
        .success());
    fs::write(
        cls_src.join("META-INF/services/dev.test.Spi"),
        "dev.test.Other",
    )
    .unwrap();
    fs::create_dir(aar_src.join("libs")).unwrap();
    assert!(Command::new(&jar_tool)
        .arg("cf")
        .arg(aar_src.join("libs/other.jar"))
        .arg("-C")
        .arg(&cls_src)
        .arg("META-INF/services")
        .status()
        .unwrap()
        .success());
    fs::write(
        aar_src.join("AndroidManifest.xml"),
        "<manifest package=\"dev.test\"><application /></manifest>\n",
    )
    .unwrap();
    fs::write(
        aar_src.join("res/values/strings.xml"),
        "<resources><string name=\"t\">ok</string></resources>\n",
    )
    .unwrap();
    fs::write(aar_src.join("assets/models/m.tflite"), b"tflite").unwrap();
    fs::write(
        aar_src.join("proguard.txt"),
        "-keep class dev.test.Bar { *; }\n",
    )
    .unwrap();
    fs::write(aar_src.join("jni/arm64-v8a/libdemo.so"), b"\x7fELF").unwrap();

    let aar = dir.path().join("demo-1.0.aar");
    assert!(Command::new(&jar_tool)
        .args([
            "cf",
            aar.to_str().unwrap(),
            "-C",
            aar_src.to_str().unwrap(),
            "."
        ])
        .status()
        .unwrap()
        .success());

    let mut out = ResolvedKotlinDeps::default();
    let digest = sha256_hex(&fs::read(&aar).unwrap());
    let cached = dir.path().join("extracted").join(&digest);
    fs::create_dir_all(&cached).unwrap();
    fs::write(cached.join(".extracted-v2"), "ok").unwrap();
    ingest_artifact(
        &aar,
        "aar",
        &digest,
        &dir.path().join("extracted"),
        &jar_tool,
        &mut out,
    )
    .unwrap();
    assert_eq!(out.artifacts.len(), 1);
    let art = &out.artifacts[0];
    assert!(art.manifest.as_ref().is_some_and(|p| p.is_file()));
    assert!(art.res_dir.as_ref().is_some_and(|p| p.is_dir()));
    assert!(art.assets_dir.as_ref().is_some_and(|p| p.is_dir()));
    assert!(art.services_dir.as_ref().is_some_and(|p| p.is_dir()));
    let descriptor = art.services_dir.as_ref().unwrap().join("dev.test.Spi");
    assert_eq!(
        fs::read_to_string(descriptor)
            .unwrap()
            .lines()
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>(),
        ["dev.test.SpiImpl # first", "dev.test.Other"]
    );
    assert_eq!(art.proguard_files, [cached.join("proguard.txt")]);
    assert_eq!(art.jni_libs["arm64-v8a"].len(), 1);
}

#[cfg(unix)]
#[test]
fn root_manifest_builds_reuse_locked_libraries_across_stages() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path();
    let repo = app.join("repo");
    write_pom_and_jar(
        &repo,
        "dev.test",
        "lib",
        "1",
        "<project><groupId>dev.test</groupId><artifactId>lib</artifactId><version>1</version></project>",
        b"library",
    );
    let config = serde_json::json!({"code":{"kotlin":{
        "dependencies":["dev.test:lib:1"],
        "repositories":[format!("file://{}",repo.display())]
    }}});
    fs::write(app.join("app.json"), config.to_string()).unwrap();
    let stage = |name: &str, release| {
        let out = app.join(name);
        // An empty jar listing means the library contributes no service providers.
        crate::stage_android_dependencies(
            app,
            &out,
            &app.join("work"),
            Path::new("/usr/bin/true"),
            release,
        )?;
        assert!(out.join("kotlin-deps.json").is_file());
        Ok::<_, String>(())
    };
    let missing = stage("missing", true).unwrap_err();
    stage("dev", false).unwrap();
    fs::rename(repo, app.join("offline")).unwrap();
    stage("release", true).unwrap();
    assert!(missing.contains("exact dev android"), "{missing}");
}
