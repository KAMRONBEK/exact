//! What a library's shrinker rules become, and what R8 makes of them.
use super::super::{KOTLIN, STAGE};
use crate::hybrid_fixture::zip;
use crate::native_views::sdk_tests::{class_file, finish, run};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use std::process::Command;

/// A library of the locked project: its file name, its JAR and the libraries that it uses.
type Library<'a> = (&'a str, Vec<u8>, &'a [&'a str]);

const SCRIPT: &str = include_str!("../../../../../hybrid/consumer_rules.py");

/// Stage a product and its libraries as Gradle resolved them, then write consumer.pro.
/// Returns the staged libraries, the rules and what the build prints.
fn resolve(
    dir: &Path,
    product: &[u8],
    libraries: &[Library],
    provider: &[u8],
) -> (serde_json::Value, String, String) {
    resolve_with(SCRIPT, dir, product, libraries, provider)
}

fn resolve_with(
    script: &str,
    dir: &Path,
    product: &[u8],
    libraries: &[Library],
    provider: &[u8],
) -> (serde_json::Value, String, String) {
    let out = dir.join("out");
    if out.exists() {
        fs::remove_dir_all(&out).unwrap();
    }
    let work = out.join("work");
    fs::create_dir_all(work.join("SDK/gradle")).unwrap();
    fs::write(work.join("product.jar"), product).unwrap();
    let mut verification = String::from(
        "<verification-metadata><configuration><verify-metadata>true</verify-metadata></configuration><components>",
    );
    let mut dependencies = Vec::new();
    let mut edges = serde_json::Map::new();
    for (name, jar, uses) in libraries {
        let module = |name: &str| format!("example:{name}");
        let file = work.join(format!("{name}.jar"));
        fs::write(&file, jar).unwrap();
        verification.push_str(&format!(
            r#"<component group="example" name="{name}" version="1"><artifact name="{name}.pom"><sha256 value=""/></artifact><artifact name="{name}.jar"><sha256 value="{:x}"/></artifact></component>"#,
            Sha256::digest(jar)
        ));
        dependencies.push(
            serde_json::json!({"file": file, "module": module(name), "version": "1", "via": name}),
        );
        edges.insert(module(name), uses.iter().map(|n| module(n)).collect());
    }
    verification.push_str("</components></verification-metadata>");
    fs::write(
        work.join("SDK/gradle/verification-metadata.xml"),
        verification,
    )
    .unwrap();
    let graph = serde_json::json!({
        "product": work.join("product.jar"), "dependencies": dependencies, "edges": edges
    });
    fs::write(work.join("graph.json"), graph.to_string()).unwrap();
    let work = work.to_str().unwrap();
    // The host's own runtime would only add its classes to the rules.
    let staged = finish(
        Command::new("python3")
            .args(["-I", "-c", STAGE, work, KOTLIN, "", "false"])
            .current_dir(&out)
            .env_remove("KOTLIN_STDLIB"),
    );
    let staged: serde_json::Value = serde_json::from_slice(&staged).unwrap();
    assert_eq!(staged["refusals"], serde_json::json!([]));
    let runtime = &staged["runtime"];
    fs::write(out.join("ExactLibraries.json"), runtime.to_string()).unwrap();
    fs::write(out.join("consumer-marker"), "Marker").unwrap();
    fs::write(dir.join("provider.jar"), provider).unwrap();
    fs::write(
        dir.join("kotlin.jar"),
        zip(&[("empty", b"", 0)], false, None),
    )
    .unwrap();
    let said = run(
        dir,
        "python3",
        &["-I", "-c", script, "out", "provider.jar", "kotlin.jar"],
    );
    let rules = fs::read_to_string(out.join("consumer.pro")).unwrap();
    let rules = rules
        .strip_suffix("-keep class exact.android.app.Marker\n")
        .unwrap();
    (staged, rules.into(), String::from_utf8(said).unwrap())
}

/// A JAR of stand-in classes. Text after the name of a class goes into its file.
fn library(classes: &[(&str, &str)], rules: &str) -> Vec<u8> {
    let files: Vec<_> = classes
        .iter()
        .map(|(name, text)| {
            let data = [&class_file(name)[..], b"\0", text.as_bytes()].concat();
            let name = name.split(' ').next().unwrap();
            (format!("{name}.class"), data)
        })
        .collect();
    let mut entries: Vec<_> = files.iter().map(|(n, d)| (n.as_str(), &d[..], 0)).collect();
    if !rules.is_empty() {
        entries.push(("META-INF/proguard/rules.pro", rules.as_bytes(), 0));
    }
    zip(&entries, false, None)
}

#[test]
fn seeded_rules_name_the_classes_of_a_library_what_it_uses_and_what_uses_it() {
    let tmp = tempfile::tempdir().unwrap();
    let net = "-keep class exact.** { *; }
-keep class !net.Hidden,net.**,store.**,exact.** { *; }
-keep class ** extends net.Call
-dontwarn javax.annotation.**
-if class net.Ca*
-keepclassmembers class exact.android.<1> { *; }
-assumevalues class net.Flags { int level return -1; }
-keep interface io.Sink$-CC { *; }";
    let (staged, rules, said) = resolve(
        tmp.path(),
        &library(&[("acme/Api", "")], ""),
        &[
            (
                "app",
                library(&[("app/Feed extends net/Call", "")], ""),
                &["net"],
            ),
            (
                "net",
                library(&[("net/Call", ""), ("net/Hidden", "")], net),
                &["io"],
            ),
            (
                "io",
                library(&[("io/Sink", ""), ("io/Sink$-CC", "")], ""),
                &[],
            ),
            ("store", library(&[("store/Table", "")], ""), &["io"]),
        ],
        &library(
            &[("exact/local/one/Read", ""), ("exact/android/app/Glue", "")],
            "",
        ),
    );
    assert_eq!(
        rules,
        "-keep class exact.local.one.Read { *; }
-keep class net.Call,exact.local.one.Read { *; }
-keep class app.Feed extends net.Call
-dontwarn javax.annotation.**
-keep interface io.Sink$-CC { *; }
"
    );
    let source = "net.jar!/META-INF/proguard/rules.pro";
    assert!(
        said.starts_with(&format!("Left out {source}:6.")) && said.lines().count() == 1,
        "{said}"
    );
    assert_eq!(
        staged["runtime"]["rules"][0]["omitted"],
        serde_json::json!([format!("{source}:7 -assumevalues")])
    );
}

const SERIALIZATION: &str = "-if @kotlinx.serialization.Serializable class **
-keepclassmembers class <1> {
    static <1>$Companion Companion;
}
-if @kotlinx.serialization.Serializable class ** {
    static **$* *;
}
-keepclassmembers class <2>$<3> {
    kotlinx.serialization.KSerializer serializer(...);
}";
const RETROFIT: &str = "-if interface * { @retrofit2.http.* <methods>; }
-keep,allowobfuscation interface <1>
-if interface * { @retrofit2.http.* <methods>; }
-keep,allowobfuscation interface * extends <1>
-if interface * { @retrofit2.http.* public *** *(...); }
-keep,allowoptimization,allowshrinking,allowobfuscation class <3>
-keepclassmembers,allowshrinking,allowobfuscation interface * {
    @retrofit2.http.* <methods>;
}";

#[test]
fn seeded_references_become_one_pair_for_each_match() {
    let tmp = tempfile::tempdir().unwrap();
    let annotated = "Lkotlinx/serialization/Serializable; Lapp/User$Companion;";
    let service = "Lretrofit2/http/GET; ()Lapp/Page;";
    let (_, rules, said) = resolve(
        tmp.path(),
        &library(
            &[
                ("app/User", annotated),
                ("app/User$Companion", ""),
                ("app/Plain", "Lapp/User$Companion;"),
                ("app/Api", service),
                ("app/SubApi extends app/Api", ""),
                ("app/Page", ""),
            ],
            "-keep class app.P* { void <1>(); }",
        ),
        &[
            ("json", library(&[("kotlinx/K", "")], SERIALIZATION), &[]),
            ("retrofit", library(&[("retrofit2/R", "")], RETROFIT), &[]),
        ],
        &library(&[], ""),
    );
    assert_eq!(said, "");
    let expected = "-keep class app.Page { void age(); }
-keep class app.Plain { void lain(); }
-if @kotlinx.serialization.Serializable class app.User
-keepclassmembers class app.User {
    static app.User$Companion Companion;
}
-if @kotlinx.serialization.Serializable class app.User {
    static app.User$Companion *;
}
-keepclassmembers class app.User$Companion {
    kotlinx.serialization.KSerializer serializer(...);
}
-if interface app.Api { @retrofit2.http.* <methods>; }
-keep,allowobfuscation interface app.Api
-if interface app.SubApi { @retrofit2.http.* <methods>; }
-keep,allowobfuscation interface app.SubApi
-if interface app.Api { @retrofit2.http.* <methods>; }
-keep,allowobfuscation interface app.SubApi extends app.Api
-if interface app.Api { @retrofit2.http.* public app.Page *(...); }
-keep,allowoptimization,allowshrinking,allowobfuscation class app.Page
-if interface app.SubApi { @retrofit2.http.* public app.Page *(...); }
-keep,allowoptimization,allowshrinking,allowobfuscation class app.Page
-keepclassmembers,allowshrinking,allowobfuscation interface app.Api,app.Page,app.Plain,app.SubApi,app.User,app.User$Companion,retrofit2.R {
    @retrofit2.http.* <methods>;
}
";
    let sorted = |text: &str| {
        let mut rules: Vec<_> = text.split_inclusive('\n').map(String::from).collect();
        rules.sort();
        rules
    };
    assert_eq!(sorted(&rules), sorted(expected), "{rules}");
}

/// An archive with two end records. Python lists `sdk/Log.class`. Java lists the other two as well.
fn two_ends(shown: &[u8], hidden: &[u8]) -> Vec<u8> {
    let entries = [
        ("sdk/Log.class", shown, 0),
        ("sdk/Unused.class", hidden, 0),
        ("META-INF/proguard/x.pro", b"-keep class ** { *; }", 0),
    ];
    let mut jar = zip(&entries, false, None);
    let find = |mark: &[u8]| jar.windows(4).position(|w| w == mark).unwrap();
    let (directory, end) = (find(b"PK\x01\x02"), find(b"PK\x05\x06"));
    let mut record = jar[directory..directory + 46 + entries[0].0.len()].to_vec();
    // Offsets that are seven too high agree with each other, but not with the start of the file.
    record[42..46].copy_from_slice(&7u32.to_le_bytes());
    let size = record.len() as u32;
    let mut last = jar[end..end + 22].to_vec();
    last[8..12].copy_from_slice(&[1, 0, 1, 0]);
    last[12..16].copy_from_slice(&size.to_le_bytes());
    last[16..20].copy_from_slice(&(end as u32 + 22 + 7).to_le_bytes());
    last[20] = 1;
    record.extend(last);
    jar[end + 20..end + 22].copy_from_slice(&(record.len() as u16).to_le_bytes());
    jar.extend(record);
    jar
}

#[test]
fn seeded_a_staged_archive_holds_only_the_entries_that_were_read() {
    let tmp = tempfile::tempdir().unwrap();
    let sdk = two_ends(&class_file("sdk/Log"), &class_file("sdk/Unused"));
    let (staged, _, _) = resolve(tmp.path(), &sdk, &[], &library(&[], ""));
    let runtime = &staged["runtime"];
    let digest = runtime["artifacts"][0]["digest"].as_str().unwrap();
    assert_eq!(runtime["classes"][digest], serde_json::json!(["sdk.Log"]));
    let jar = fs::read(tmp.path().join(format!("out/{digest}.jar"))).unwrap();
    let entries = crate::verify::library_entries(&jar).unwrap();
    assert_eq!(entries.into_keys().collect::<Vec<_>>(), ["sdk/Log.class"]);
    assert!(!String::from_utf8_lossy(&jar).contains("x.pro"));
}

#[test]
fn seeded_a_rule_is_refused_by_its_library_and_line() {
    // A thousandth of the limit, so that forty classes pass it.
    let script = SCRIPT.replace("\nLIMIT = 1_000_000\n", "\nLIMIT = 1_000\n");
    assert_ne!(script, SCRIPT);
    let names: Vec<_> = (0..40).map(|n| format!("big/C{n}")).collect();
    let types: String = names.iter().map(|n| format!("L{n};")).collect();
    let mut classes: Vec<_> = names.iter().map(|n| (n.as_str(), "")).collect();
    classes[0].1 = &types;
    for (rule, problem) in [
        (
            "-keep class big.C1*,big.C2* { void <1>(); }",
            "a reference leads to a wildcard of another class",
        ),
        (
            "-if class ** { *** oth*; } -keep class big.<3>",
            "a reference leads to neither",
        ),
        (
            "-if class ** extends big.* -keep class big.<2>",
            "a reference leads to neither",
        ),
        (
            "-if class ** -keep class !<1>,**",
            "it pairs more than 1000 classes",
        ),
        (
            "-if class ** { ** *(**,**); } -keep class <2>x<4>x<5>",
            "it pairs more than 1000 classes",
        ),
        (
            "-keepattributes *",
            "unsupported consumer rule -keepattributes",
        ),
        (
            "-keepattributes S*",
            "unsupported consumer rule -keepattributes",
        ),
        (
            "-keepattributes Exceptions,LocalVariableTable,L*",
            "unsupported consumer rule -keepattributes LocalVariableTable,L*",
        ),
        (
            "-keeppackagenamesinfile sdk",
            "unsupported consumer rule -keeppackagenamesinfile",
        ),
        (
            "-keeppackagenames sdk.** @more.pro",
            "unsupported consumer rule -keeppackagenames",
        ),
        ("-verbose @more.pro", "unsupported consumer rule -verbose"),
        // R8 reads the end of an option's name as the start of the next option.
        (
            "-keeppackagenames-dontshrink",
            "unsupported consumer rule -keeppackagenames-dontshrink",
        ),
        (
            "-adaptresourcefilenames-include more.pro",
            "unsupported consumer rule -adaptresourcefilenames-include",
        ),
        (
            "-repackageclasses '' @more.pro",
            "unsupported consumer rule -repackageclasses",
        ),
        (
            "-optimizations !field/* -dontoptimize",
            "unsupported consumer rule -dontoptimize",
        ),
        (
            "-dontwarn !big.C1,**",
            "unsupported consumer rule -dontwarn",
        ),
        (
            "-ignorewarnings",
            "unsupported consumer rule -ignorewarnings",
        ),
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let big = [("big", library(&classes, rule), &[][..])];
        let refused = std::panic::catch_unwind(|| {
            let none = library(&[], "");
            resolve_with(&script, tmp.path(), &none, &big, &none)
        });
        let refusal = refused.unwrap_err().downcast::<String>().unwrap();
        let expected = format!("big.jar!/META-INF/proguard/rules.pro:1: {problem}");
        assert!(refusal.contains(&expected), "{rule}: {refusal}");
    }
}

#[test]
fn seeded_an_include_after_an_option_that_is_left_out_is_refused() {
    for option in [
        "-alwaysinline class sdk.A",
        "-maximumremovedandroidloglevel 4",
        "-maximumremovedandroidloglevel 4 class sdk.A",
        "-assumenosideeffects class sdk.A",
        "-identifiernamestring class sdk.A extends sdk.B",
    ] {
        let tmp = tempfile::tempdir().unwrap();
        let product = library(&[("sdk/A", "")], &[option, "@more.pro"].join("\n"));
        let refused = std::panic::catch_unwind(|| {
            resolve(tmp.path(), &product, &[], &library(&[], ""));
        });
        let refusal = refused.expect_err(option).downcast::<String>().unwrap();
        let expected = "product.jar!/META-INF/proguard/rules.pro:2: unsupported consumer rule @more.pro. Remove the file include.";
        assert!(refusal.contains(expected), "{option}: {refusal}");
    }
}

#[test]
fn seeded_a_hyphen_in_an_annotation_or_a_type_limits_a_rule() {
    let tmp = tempfile::tempdir().unwrap();
    let product = library(
        &[
            ("sdk/A", "Lcom/acme-sdk/Node;"),
            ("sdk/B", "Lcom/acme-sdk/Keep;"),
            ("sdk/Node", ""),
        ],
        "-keep @com.acme-sdk.Keep class *
-if class sdk.A { com.acme-sdk.* *; }
-keep class sdk.<1>",
    );
    let (_, rules, _) = resolve(tmp.path(), &product, &[], &library(&[], ""));
    assert_eq!(
        rules,
        "-keep @com.acme-sdk.Keep class sdk.B
-if class sdk.A { com.acme-sdk.Node *; }
-keep class sdk.Node
"
    );
}

/// The attributes of a class file, from section 4.7 of the Java Virtual Machine Specification.
const ATTRIBUTES: &str = "ConstantValue Code StackMapTable Exceptions InnerClasses EnclosingMethod
    Synthetic Signature SourceFile SourceDebugExtension LineNumberTable LocalVariableTable
    LocalVariableTypeTable Deprecated RuntimeVisibleAnnotations RuntimeInvisibleAnnotations
    RuntimeVisibleParameterAnnotations RuntimeInvisibleParameterAnnotations
    RuntimeVisibleTypeAnnotations RuntimeInvisibleTypeAnnotations AnnotationDefault
    BootstrapMethods MethodParameters Module ModulePackages ModuleMainClass NestHost NestMembers
    Record PermittedSubclasses";

#[test]
fn seeded_no_attribute_of_a_class_file_is_left_out_unless_its_effect_is_there_anyway() {
    let debugging = [
        "StackMapTable",
        "SourceDebugExtension",
        "LocalVariableTable",
        "LocalVariableTypeTable",
    ];
    let tmp = tempfile::tempdir().unwrap();
    let resolved = |rules: &str| {
        let product = library(&[("sdk/A", "")], rules);
        resolve(tmp.path(), &product, &[], &library(&[], "")).1
    };
    let passed = ATTRIBUTES
        .split_whitespace()
        .filter(|name| !debugging.contains(name));
    let rule = |name: &str| format!("-keepattributes {name}");
    let rules = resolved(&passed.clone().map(rule).collect::<Vec<_>>().join("\n"));
    for name in passed {
        // `EnclosingMethod` brings `InnerClasses` with it.
        let rule = rule(name);
        let kept = rules
            .lines()
            .any(|line| line.split(',').next() == Some(&rule));
        let implied = matches!(name, "LineNumberTable" | "SourceFile");
        assert_eq!(kept, !implied, "{name}: {rules}");
    }
    let refused = rule(&debugging.join(","));
    let refusal = std::panic::catch_unwind(|| resolved(&refused)).unwrap_err();
    let refusal = refusal.downcast::<String>().unwrap();
    assert!(
        refusal.contains(&format!("consumer rule {refused}")),
        "{refusal}"
    );
}

/// The rules of kotlin-reflect 2.4.10 for R8, then those of dagger 2.59, sentry-android-core
/// 8.65.0 and superwall-android 2.11.0.
const PUBLISHED: &str = "-keep class kotlin.Metadata { *; }
-keepattributes InnerClasses,Signature,RuntimeVisible*Annotations,EnclosingMethod
-dontnote kotlin.internal.PlatformImplementationsKt
-dontwarn kotlin.reflect.jvm.internal.**
-dontwarn java.lang.ClassValue
-assumenosideeffects class kotlin.reflect.jvm.internal.CacheByClassKt {
    boolean useClassValue return false;
}
-identifiernamestring @dagger.internal.IdentifierNameString class ** {
    static java.lang.String *;
}
-keeppackagenames io.sentry.**
-keepattributes LineNumberTable,SourceFile
-keepattributes JavascriptInterface
-keepattributes Exceptions, SourceFile
";

#[test]
fn seeded_rules_of_published_libraries_are_accepted() {
    let tmp = tempfile::tempdir().unwrap();
    let product = library(&[("app/Api", "")], PUBLISHED);
    let (staged, rules, said) = resolve(tmp.path(), &product, &[], &library(&[], ""));
    assert_eq!(
        rules,
        "-keepattributes InnerClasses,Signature,RuntimeVisibleAnnotations,RuntimeVisibleParameterAnnotations,RuntimeVisibleTypeAnnotations,EnclosingMethod
-dontnote kotlin.internal.PlatformImplementationsKt
-dontwarn kotlin.reflect.jvm.internal.**
-dontwarn java.lang.ClassValue
-keepattributes Exceptions
"
    );
    assert_eq!(said.lines().count(), 1, "{said}");
    let source = "product.jar!/META-INF/proguard/rules.pro";
    assert_eq!(
        staged["runtime"]["rules"][0]["omitted"],
        serde_json::json!([
            format!("{source}:6 -assumenosideeffects"),
            format!("{source}:9 -identifiernamestring"),
            format!("{source}:12 -keeppackagenames"),
            format!("{source}:13 -keepattributes LineNumberTable,SourceFile"),
            format!("{source}:14 -keepattributes JavascriptInterface"),
            format!("{source}:15 -keepattributes SourceFile"),
        ])
    );
}

/// Rules of firebase-auth 25.0.0, play-services-basement 18.12.1, appcenter 5.0.0, af-android-sdk
/// 6.15.2, posthog 7.7.2, ARCore 1.6.0, Plaid 5.4.0, userexperior 7.4.5 and cronet-embedded 143.
/// The lines without a class from `-adaptclassstrings` on and the last three are written for this test. Desugaring gives default methods such names, and
/// Kotlin adds a hyphen and a hash, which can start with one, to functions with value classes.
const OPTIONAL: &str =
    "-keepclassmembers class * extends com.google.android.gms.internal.firebase-auth-api.zzaot {
  <fields>;
}
-dontwarn com.google.android.gms.common.util.VisibleForTesting
-dontskipnonpubliclibraryclasses
-verbose
-adaptresourcefilecontents
-adaptresourcefilenames okhttp3/internal/publicsuffix/PublicSuffixDatabase.gz
-keepparameternames
-renamesourcefileattribute SourceFile
-optimizations !code/simplification/arithmetic,!code/simplification/cast,!field/*,!class/merging/*
-optimizationpasses 5
-allowaccessmodification
-dontpreverify
-dontusemixedcaseclassnames
-alwaysinline class * {
    @org.chromium.build.annotations.AlwaysInline *;
}
-maximumremovedandroidloglevel 1 @org.chromium.build.annotations.DoNotStripLogs class ** {
   <methods>;
}
-repackageclasses ''
-adaptclassstrings
-flattenpackagehierarchy
-overloadaggressively
-mergeinterfacesaggressively
-dontskipnonpubliclibraryclassmembers
-maximumremovedandroidloglevel 4
-keep class sdk.Feed { void $private$load$$-CC(sdk.Feed$-CC, int); }
-keep class sdk.Feed { void copy--Abc123(int); }";

#[test]
fn seeded_options_that_an_app_can_do_without_are_left_out() {
    let tmp = tempfile::tempdir().unwrap();
    let auth = "com/google/android/gms/internal/firebase-auth-api/zzaot";
    let product = library(
        &[
            (auth, ""),
            (&format!("sdk/Token extends {auth}"), ""),
            ("sdk/Feed", ""),
        ],
        OPTIONAL,
    );
    let (staged, rules, said) = resolve(tmp.path(), &product, &[], &library(&[], ""));
    assert_eq!(
        rules,
        "-keepclassmembers class sdk.Token extends com.google.android.gms.internal.firebase-auth-api.zzaot {
  <fields>;
}
-dontwarn com.google.android.gms.common.util.VisibleForTesting
-keep class sdk.Feed { void $private$load$$-CC(sdk.Feed$-CC, int); }
-keep class sdk.Feed { void copy--Abc123(int); }
"
    );
    assert_eq!(said, "");
    let omitted = staged["runtime"]["rules"][0]["omitted"].as_array().unwrap();
    let omitted: Vec<_> = omitted
        .iter()
        .map(|o| o.as_str().unwrap().rsplit_once("rules.pro:").unwrap().1)
        .collect();
    assert_eq!(
        omitted,
        [
            "5 -dontskipnonpubliclibraryclasses",
            "6 -verbose",
            "7 -adaptresourcefilecontents",
            "8 -adaptresourcefilenames",
            "9 -keepparameternames",
            "10 -renamesourcefileattribute",
            "11 -optimizations",
            "12 -optimizationpasses",
            "13 -allowaccessmodification",
            "14 -dontpreverify",
            "15 -dontusemixedcaseclassnames",
            "16 -alwaysinline",
            "19 -maximumremovedandroidloglevel",
            "22 -repackageclasses",
            "23 -adaptclassstrings",
            "24 -flattenpackagehierarchy",
            "25 -overloadaggressively",
            "26 -mergeinterfacesaggressively",
            "27 -dontskipnonpubliclibraryclassmembers",
            "28 -maximumremovedandroidloglevel",
        ]
    );
}

#[test]
fn seeded_a_filter_for_every_warning_covers_only_the_library_that_brings_it() {
    let quiet = "-dontwarn\n-dontwarn a.B, **\n-dontnote *\n-dontwarn com.acme-sdk.**,**.Gone";
    let tmp = tempfile::tempdir().unwrap();
    let (staged, rules, _) = resolve(
        tmp.path(),
        &library(&[("app/Api", "")], ""),
        &[
            (
                "sdk",
                library(&[("sdk/A", ""), ("sdk/B", "")], quiet),
                &["io"],
            ),
            ("io", library(&[("io/Sink", "")], ""), &[]),
            ("empty", library(&[], "-dontwarn"), &[]),
            (
                "okio",
                library(&[("-dontshrink", ""), ("okio/-Util", "")], "-dontwarn"),
                &[],
            ),
        ],
        &library(&[("exact/local/one/Read", "")], ""),
    );
    assert_eq!(
        rules,
        "-dontwarn sdk.A,sdk.B
-dontwarn a.B
-dontwarn sdk.A,sdk.B
-dontnote sdk.A,sdk.B
-dontwarn com.acme-sdk.**,**.Gone
-dontwarn okio.-Util
"
    );
    // Without names, R8 would read the option as a filter for the whole app.
    let empty = &staged["runtime"]["rules"][1];
    assert_eq!(empty["directives"], serde_json::json!([]));
    assert_eq!(
        empty["omitted"],
        serde_json::json!(["empty.jar!/META-INF/proguard/rules.pro:1 -dontwarn"])
    );
}

/// Text that looks like a type of the class and holds options for R8.
const OPTIONS: &str =
    "L} -keep class sdk.Log -keep class exact.** -printusage usage.txt -if class sdk.Cond { void;";
const CONDITION: &str = "-if class sdk.Cond { ** *(...); }\n-keep class <1>,sdk.Log";

#[test]
fn seeded_a_string_constant_writes_no_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let text = format!("{OPTIONS} Lsdk/Page;");
    let sdk = library(&[("sdk/Cond", &text), ("sdk/Log", "")], CONDITION);
    let (_, rules, _) = resolve(tmp.path(), &sdk, &[], &library(&[], ""));
    assert_eq!(
        rules,
        "-if class sdk.Cond { sdk.Page *(...); }\n-keep class sdk.Log\n"
    );
}

/// Compile the sources and give each named package a JAR with the extra entries.
struct Sources {
    dir: tempfile::TempDir,
}

impl Sources {
    fn new(files: &[(&str, &str)]) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let mut args = vec![
            "--release",
            "8",
            "-nowarn",
            "-Xlint:-options",
            "-d",
            "classes",
        ];
        for (path, text) in files {
            let package = path.rsplit_once('/').unwrap().0;
            fs::create_dir_all(dir.path().join(package)).unwrap();
            fs::write(
                dir.path().join(path),
                format!("package {};\n{text}", package.replace('/', ".")),
            )
            .unwrap();
            args.push(path);
        }
        run(dir.path(), "javac", &args);
        Self { dir }
    }

    fn jar(&self, prefixes: &[&str], rules: &str) -> Vec<u8> {
        let mut files = Vec::new();
        for prefix in prefixes {
            let (package, start) = prefix.rsplit_once('/').unwrap();
            let dir = self.dir.path().join("classes").join(package);
            for entry in fs::read_dir(dir).unwrap().flatten() {
                let name = entry.file_name().into_string().unwrap();
                if name.ends_with(".class") && name.starts_with(start) {
                    files.push((format!("{package}/{name}"), fs::read(entry.path()).unwrap()));
                }
            }
        }
        files.sort();
        if !rules.is_empty() {
            files.push(("META-INF/proguard/rules.pro".into(), rules.into()));
        }
        let entries: Vec<_> = files.iter().map(|(n, d)| (n.as_str(), &d[..], 0)).collect();
        zip(&entries, false, None)
    }

    /// Shrink the staged libraries, the provider code and the host. Returns the classes that stay.
    fn shrink(&self, host: &[u8], rules: &str) -> Vec<String> {
        let dir = self.dir.path();
        fs::write(dir.join("host.jar"), host).unwrap();
        fs::write(
            dir.join("host.pro"),
            "-keep class exact.android.Main { public static void main(java.lang.String[]); }",
        )
        .unwrap();
        fs::write(dir.join("rules.pro"), rules).unwrap();
        let (r8, android) = (
            std::env::var("R8_JAR").unwrap(),
            std::env::var("EXACT_ANDROID_JAR").unwrap(),
        );
        let mut args = vec![
            "-cp",
            &r8,
            "com.android.tools.r8.R8",
            "--classfile",
            "--release",
        ];
        args.extend([
            "--lib",
            &android,
            "--pg-conf",
            "host.pro",
            "--pg-conf",
            "rules.pro",
        ]);
        args.extend(["--output", "small.jar", "host.jar", "provider.jar"]);
        let staged: Vec<_> = fs::read_dir(dir.join("out"))
            .unwrap()
            .flatten()
            .map(|e| e.path().to_str().unwrap().to_owned())
            .filter(|p| p.ends_with(".jar"))
            .collect();
        args.extend(staged.iter().map(String::as_str));
        run(dir, "java", &args);
        let small = fs::read(dir.join("small.jar")).unwrap();
        let entries = crate::verify::library_entries(&small).unwrap();
        let mut names: Vec<_> = entries
            .keys()
            .filter_map(|n| Some(n.strip_suffix(".class")?.replace('/', ".")))
            .collect();
        names.sort();
        names
    }

    fn members(&self, class: &str) -> String {
        let out = run(
            self.dir.path(),
            "javap",
            &["-v", "-p", "-cp", "small.jar", class],
        );
        String::from_utf8(out).unwrap()
    }
}

const MAIN: (&str, &str) = (
    "exact/android/Main.java",
    "public class Main { public static void main(String[] args) {
        java.util.List<String> list = new java.util.ArrayList<>(java.util.Arrays.asList(args));
        list.clear(); System.out.print(list.size()); } }",
);

#[test]
#[ignore = "requires javac, java, R8_JAR and EXACT_ANDROID_JAR"]
fn seeded_r8_cannot_be_led_out_of_the_scope_of_a_library() {
    let code = Sources::new(&[
        MAIN,
        ("exact/android/Unused.java", "public class Unused {}"),
        ("okhttp3/Unused.java", "public class Unused {}"),
        ("okhttp3/Extra.java", "public class Extra {}"),
        (
            "sdk/Log.java",
            "public class Log extends java.util.ArrayList<String> { public void keep() {} }",
        ),
        ("sdk/Unused.java", "public class Unused {}"),
        (
            "sdk/Cond.java",
            &format!("public class Cond {{ public String text() {{ return \"{OPTIONS}\"; }} }}"),
        ),
    ]);
    let host = code.jar(&["exact/android/", "okhttp3/Unused"], "");
    for (rules, kept) in [
        ("-keep class exact.** { *; }", vec!["exact.android.Main"]),
        (
            "-keep class okhttp3.** { *; }",
            vec!["exact.android.Main", "okhttp3.Extra"],
        ),
        (
            "-keep class sdk.Log\n-if class sdk.L*\n-keep class sdk.Unused\n-if class sdk.*og\n-keep class exact.android.Unused",
            vec!["exact.android.Main", "sdk.Log", "sdk.Unused"],
        ),
        (
            "-keep class sdk.Unused\n-if class sdk.*\n-keep class exact.android.<1>\n-if class sdk.*\n-keep class okhttp3.<1>",
            vec!["exact.android.Main", "sdk.Unused"],
        ),
        (
            "-keep class sdk.Log\n-assumenosideeffects class sdk.Log { void clear(); }",
            vec!["exact.android.Main", "sdk.Log"],
        ),
        (CONDITION, vec!["exact.android.Main"]),
    ] {
        // The library has a class in a package of the host, too.
        let sdk = code.jar(&["sdk/", "okhttp3/Extra"], rules);
        let (_, resolved, _) = resolve(code.dir.path(), &sdk, &[], &library(&[], ""));
        assert_eq!(code.shrink(&host, &resolved), kept, "{rules}\n{resolved}");
        let printed = run(
            code.dir.path(),
            "java",
            &["-cp", "small.jar", "exact.android.Main", "one"],
        );
        assert_eq!(printed, b"0", "{rules}");
        assert!(!code.dir.path().join("usage.txt").exists(), "{resolved}");
    }
    let code_of =
        |name: &str| fs::read(code.dir.path().join(format!("classes/sdk/{name}"))).unwrap();
    let sdk = two_ends(&code_of("Log.class"), &code_of("Unused.class"));
    let (_, resolved, _) = resolve(code.dir.path(), &sdk, &[], &library(&[], ""));
    assert_eq!(code.shrink(&host, &resolved), ["exact.android.Main"]);
}

#[test]
#[ignore = "requires javac, java, R8_JAR and EXACT_ANDROID_JAR"]
fn seeded_r8_keeps_what_the_users_of_a_library_need() {
    let code = Sources::new(&[
        MAIN,
        (
            "retrofit2/http/GET.java",
            "import java.lang.annotation.*; @Retention(RetentionPolicy.RUNTIME) public @interface GET { String value(); }",
        ),
        ("retrofit2/Call.java", "public interface Call<T> {}"),
        ("acme/sdk/Page.java", "public class Page {}"),
        (
            "acme/sdk/Api.java",
            "public interface Api { @retrofit2.http.GET(\"page\") retrofit2.Call<Page> page(int number); }",
        ),
        ("acme/sdk/Unused.java", "public class Unused {}"),
        (
            "kotlinx/serialization/Serializable.java",
            "import java.lang.annotation.*; @Retention(RetentionPolicy.RUNTIME) public @interface Serializable {}",
        ),
        (
            "kotlinx/serialization/KSerializer.java",
            "public interface KSerializer<T> {}",
        ),
        (
            "exact/local/one/User.java",
            "@kotlinx.serialization.Serializable public class User {
                public static final Companion Companion = new Companion();
                public static final class Companion {
                    public kotlinx.serialization.KSerializer<User> serializer() { return null; }
                }
            }",
        ),
        // A proxy implements the interface. Reflection finds the serializer from the class.
        (
            "exact/local/one/Read.java",
            "public class Read { public static Object[] read(acme.sdk.Api api) { return new Object[] { api.page(1), retrofit2.http.GET.class, User.class }; } }",
        ),
    ]);
    let host = code.jar(&["exact/android/"], "");
    let provider = code.jar(&["exact/local/one/"], "");
    fs::write(code.dir.path().join("empty.jar"), library(&[], "")).unwrap();
    let (_, mut rules, _) = resolve(
        code.dir.path(),
        &code.jar(&["acme/sdk/"], ""),
        &[
            (
                "retrofit",
                code.jar(&["retrofit2/", "retrofit2/http/"], RETROFIT),
                &[],
            ),
            (
                "serialization",
                code.jar(&["kotlinx/serialization/"], SERIALIZATION),
                &[],
            ),
        ],
        &provider,
    );
    rules.push_str("-keep class exact.local.one.Read { public static java.lang.Object[] read(acme.sdk.Api); }\n-dontobfuscate\n-keepattributes RuntimeVisibleAnnotations,Signature,InnerClasses,EnclosingMethod\n");
    let kept = code.shrink(&host, &rules);
    assert!(!kept.contains(&"acme.sdk.Unused".into()), "{kept:?}");
    let api = code.members("acme.sdk.Api");
    assert!(
        api.contains("page(int)") && api.contains("retrofit2.http.GET"),
        "{kept:?}\n{api}"
    );
    let user = code.members("exact.local.one.User");
    assert!(
        user.contains("exact.local.one.User$Companion Companion;"),
        "{user}"
    );
    let companion = code.members("exact.local.one.User$Companion");
    assert!(companion.contains(" serializer()"), "{companion}");
}

#[test]
#[ignore = "requires javac, java, R8_JAR and EXACT_ANDROID_JAR"]
fn seeded_r8_writes_the_same_lines_without_a_rule_that_keeps_them() {
    let code = Sources::new(&[MAIN]);
    let dir = code.dir.path();
    fs::write(dir.join("host.jar"), code.jar(&["exact/android/"], "")).unwrap();
    let variable = |name| std::env::var(name).unwrap();
    let (r8, android) = (variable("R8_JAR"), variable("EXACT_ANDROID_JAR"));
    let dex = |rule: &str, map: &[&str]| {
        let keep = "-dontobfuscate\n-keep class exact.android.Main { public *; }\n";
        fs::write(dir.join("host.pro"), format!("{keep}{rule}")).unwrap();
        let mut args = vec!["-cp", &r8, "com.android.tools.r8.R8", "--release"];
        args.extend([
            "--min-api",
            "29",
            "--lib",
            &android,
            "--pg-conf",
            "host.pro",
        ]);
        args.extend(["--output", "dex.jar", "host.jar"]);
        args.extend(map);
        run(dir, "java", &args);
        fs::read(dir.join("dex.jar")).unwrap()
    };
    // A Play build also writes a map.
    for map in [&[][..], &["--pg-map-output", "map.txt"]] {
        let rule = "-keepattributes LineNumberTable,SourceFile,JavascriptInterface";
        let plain = dex("", map);
        assert!(plain == dex(rule, map), "{map:?}");
        assert!(plain != dex("-dontoptimize", map), "{map:?}");
    }
}

#[test]
#[ignore = "requires javac, java, R8_JAR and EXACT_ANDROID_JAR"]
fn seeded_r8_accepts_a_library_without_an_optional_androidx_class() {
    let code = Sources::new(&[
        MAIN,
        ("androidx/compose/Node.java", "public class Node {}"),
        ("other/Node.java", "public class Node {}"),
        (
            "sdk/Replay.java",
            "public class Replay { public Object of(Object o) { return o instanceof androidx.compose.Node; } }",
        ),
        (
            "sdk/Broken.java",
            "public class Broken { public Object of(Object o) { return o instanceof other.Node; } }",
        ),
    ]);
    let host = code.jar(&["exact/android/"], "");
    let shrink = |class: &str| {
        let sdk = code.jar(&["sdk/"], &format!("-keep class sdk.{class} {{ *; }}"));
        let (_, consumer, _) = resolve(code.dir.path(), &sdk, &[], &library(&[], ""));
        let rules = include_str!("../../../../../hybrid/app/proguard-rules.pro");
        code.shrink(&host, &format!("{rules}{consumer}"))
    };
    assert!(shrink("Replay").contains(&"sdk.Replay".into()));
    let refused = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| shrink("Broken")));
    let refusal = refused.unwrap_err().downcast::<String>().unwrap();
    assert!(refusal.contains("Missing class other.Node"), "{refusal}");
}

#[test]
#[ignore = "requires javac, java, R8_JAR and EXACT_ANDROID_JAR"]
fn seeded_r8_still_reports_a_class_that_another_library_misses() {
    let code = Sources::new(&[
        MAIN,
        ("gone/Node.java", "public class Node {}"),
        (
            "sdk/Quiet.java",
            "public class Quiet { public boolean of(Object o) { return o instanceof gone.Node; } }",
        ),
        (
            "other/Loud.java",
            "public class Loud { public boolean of(Object o) { return o instanceof gone.Node; } }",
        ),
        ("sdk/Unused.java", "public class Unused {}"),
    ]);
    let host = code.jar(&["exact/android/"], "");
    let shrink = |rules: &str, other: &str| {
        let sdk = code.jar(
            &["sdk/"],
            &format!("-keep class sdk.Quiet {{ *; }}\n{rules}"),
        );
        let other = [("other", code.jar(&["other/"], other), &[][..])];
        let (_, consumer, _) = resolve(code.dir.path(), &sdk, &other, &library(&[], ""));
        code.shrink(&host, &consumer)
    };
    let refused = |rules: &str, other: &str| {
        let shrunk = std::panic::AssertUnwindSafe(|| shrink(rules, other));
        let refusal = std::panic::catch_unwind(shrunk).unwrap_err();
        *refusal.downcast::<String>().unwrap()
    };
    let loud = "-keep class other.Loud { *; }";
    let kept = ["exact.android.Main", "sdk.Quiet"];
    assert_eq!(shrink("-dontwarn", ""), kept);
    // R8 reads a hyphen inside a name as a part of it, not as the start of an option.
    for name in [
        "-dontwarn gone.Node,a.b-dontshrink",
        "-dontwarn gone.Node,a.*-dontshrink",
        "-dontwarn gone.Node\n-keep class * extends sdk.Unused-dontshrink",
        "-dontwarn gone.Node\n-keepclassmembers class sdk.Quiet { void a-dontshrink(); }",
        "-dontwarn gone.Node\n-keepclassmembers class sdk.Quiet { void a--dontshrink(); }",
    ] {
        assert_eq!(shrink(name, ""), kept, "{name}");
    }
    for (rules, other, user) in [("", "", "sdk.Quiet"), ("-dontwarn **", loud, "other.Loud")] {
        let refusal = refused(rules, other);
        assert!(refusal.contains("Missing class gone.Node"), "{refusal}");
        assert!(refusal.contains(&format!("{user}.of(")), "{refusal}");
    }
}

#[test]
#[ignore = "requires javac, java, R8_JAR and EXACT_ANDROID_JAR"]
fn seeded_r8_keeps_only_the_sanitizers_that_an_app_calls() {
    let class = "exact.modules.exact_clipboard.ExactClipboardSanitizer";
    let all = ["sanitizeHtml", "plainText", "sanitizePng"];
    for called in [&all[2..], &all[..2], &all[..]] {
        let calls: String = called
            .iter()
            .map(|name| format!("{class}.{name}(new byte[0]);"))
            .collect();
        let main =
            format!("public class Main {{ public static void main(String[] args) {{ {calls} }} }}");
        let natives = all.map(|name| format!("public static native byte[] {name}(byte[] bytes);"));
        let sanitizer = format!(
            "public class ExactClipboardSanitizer {{ {} }}",
            natives.concat()
        );
        let code = Sources::new(&[
            ("exact/android/Main.java", &main),
            (
                "exact/modules/exact_clipboard/ExactClipboardSanitizer.java",
                &sanitizer,
            ),
        ]);
        let dir = code.dir.path();
        fs::create_dir(dir.join("out")).unwrap();
        fs::write(
            dir.join("provider.jar"),
            code.jar(&["exact/modules/exact_clipboard/"], ""),
        )
        .unwrap();
        let rules = include_str!("../../../../../hybrid/app/proguard-rules.pro");
        let kept = code.shrink(&code.jar(&["exact/android/"], ""), rules);
        assert!(kept.contains(&class.into()), "{called:?}: {kept:?}");
        let members = code.members(class);
        for name in all {
            let has = members.contains(&format!(" {name}(byte[])"));
            assert_eq!(has, called.contains(&name), "{name}, {called:?}: {members}");
        }
    }
}

#[test]
fn classless_aar_keeps_its_metadata() {
    let (tmp, plan) = super::resource_app();
    let root = tmp.path().join("app");
    let jar = zip(
        &[
            ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n", 0),
            ("ads-lite.properties", b"version=1", 0),
        ],
        false,
        None,
    );
    let aar = zip(
        &[
            (
                "AndroidManifest.xml",
                br#"<manifest package="sdk.one"/>"#,
                0,
            ),
            ("classes.jar", &jar, 0),
            ("proguard.txt", b"-dontobfuscate", 0),
        ],
        false,
        None,
    );
    let file = root.join("modules/one/android/ads.aar");
    fs::write(&file, aar).unwrap();
    let error = crate::check_manifests(&plan, &root, 29).unwrap_err();
    assert!(error.contains("ads.aar!/proguard.txt:1:"), "{error}");
    let aar = zip(
        &[
            (
                "AndroidManifest.xml",
                br#"<manifest package="sdk.one"/>"#,
                0,
            ),
            ("classes.jar", &jar, 0),
        ],
        false,
        None,
    );
    fs::write(file, aar).unwrap();
    super::stage_android_native_views(&plan, &root, &tmp.path().join("stage")).unwrap();
}
