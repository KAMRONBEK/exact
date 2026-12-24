use crate::delivery::{apk_id, feature_host};
use crate::delivery_fixture::{app_with, key, now, signed_root, DAY};
use crate::hybrid_verify::delivery::{
    check, content, Apk, APPLICATION, BOOTSTRAP, EMBEDDED, LIB, METHODS, NATIVE,
};
use crate::hybrid_verify::{parse_verify_hybrid_args, verify_hybrid_with};
use crate::hybrid_verify::{HybridExpectation, HybridVerifyOptions};
use crate::hybrid_verify_tests::{build_zip, minimal_dex, minimal_plan_bytes, MockTools};
use crate::verify::Entry;
use crate::Result;
use exact_delivery::{Blob, DeliveryBootstrap, ANDROID_HOST};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::Write;

const PLAN: &[u8] = b"plan";

/// An APK with all that signed updates add, which each test changes in one place.
struct Built {
    app: tempfile::TempDir,
    entries: BTreeMap<String, Vec<u8>>,
    dex: HashSet<String>,
    tools: MockTools,
    cleartext: bool,
}

impl Built {
    fn new() -> Self {
        let app = app_with(&signed_root(&key(), now() - DAY));
        let source = std::fs::read(app.path().join("delivery.json")).unwrap();
        let mut bootstrap: serde_json::Value = serde_json::from_slice(&source).unwrap();
        let blob = |bytes: &[u8]| Blob {
            sha256: Sha256::digest(bytes).into(),
            bytes: bytes.len() as u64,
        };
        let embedded = [("app.plan", PLAN), ("app.ibc", b"code")];
        let embedded = embedded.map(|(name, bytes)| (name.to_owned(), blob(bytes)));
        let embedded = BTreeMap::from(embedded);
        let mut linked = feature_host().plan_files(&embedded);
        linked.insert(ANDROID_HOST.into());
        bootstrap["linked_capabilities"] = serde_json::json!(linked);
        let entries = [
            ("assets/app.plan", PLAN.to_vec()),
            ("assets/app.ibc", b"code".to_vec()),
            (BOOTSTRAP, bootstrap.to_string().into_bytes()),
            (EMBEDDED, serde_json::to_vec(&embedded).unwrap()),
            (LIB, b"library".to_vec()),
        ];
        let exports = METHODS.map(|m| format!("Java_exact_android_DeliveryNative_{m} T 0 1\n"));
        let mut tools = MockTools::plain("com.example", false);
        tools = tools.with_android_exports(&exports.concat());
        tools.tree = tools.tree.replace(
            "E: application (line=2)\n",
            &format!(
                "E: application (line=2)\n        A: http://schemas.android.com/apk/res/android:name(0x01010003)=\"{APPLICATION}\"\n"
            ),
        );
        let mut built = Self {
            app,
            entries: entries.map(|(n, bytes)| (n.to_owned(), bytes)).into(),
            dex: [NATIVE, APPLICATION].map(str::to_owned).into(),
            tools,
            cleartext: false,
        };
        built.identify();
        built
    }

    /// Writes the identity of the APK as it is now.
    fn identify(&mut self) {
        let mut bootstrap: DeliveryBootstrap =
            serde_json::from_slice(&self.entries[BOOTSTRAP]).unwrap();
        let files = self.contents().into_iter();
        bootstrap.embedded_bundle_id = Some(apk_id(&bootstrap, files));
        let bootstrap = serde_json::to_vec(&bootstrap).unwrap();
        self.entries.insert(BOOTSTRAP.into(), bootstrap);
    }

    fn contents(&self) -> HashMap<&str, [u8; 32]> {
        let digest = |bytes: &Vec<u8>| Sha256::digest(bytes).into();
        let entries = self.entries.iter();
        entries.map(|(n, bytes)| (&**n, digest(bytes))).collect()
    }

    fn check(&self, expected: bool) -> Result<()> {
        let entries = self.entries.iter().map(|(n, bytes)| (&**n, &**bytes));
        let apk = Apk {
            expected,
            allow_cleartext: self.cleartext,
            entries: &entries.collect(),
            contents: &self.contents(),
            app_dir: Some(self.app.path()),
            dex: &self.dex,
            tree: &self.tools.tree,
        };
        check(&apk, &self.tools)
    }

    fn change(&mut self, name: &str, from: &str, to: &str) {
        let entry = self.entries.get_mut(name).unwrap();
        let text = String::from_utf8(entry.clone()).unwrap();
        assert!(text.contains(from), "{text}");
        *entry = text.replace(from, to).into_bytes();
        self.identify();
    }
}

#[test]
fn an_apk_with_signed_updates_needs_every_part_of_them() {
    Built::new().check(true).unwrap();
    let refused = |change: &dyn Fn(&mut Built), reason: &str| {
        let mut built = Built::new();
        change(&mut built);
        let error = built.check(true).expect_err(reason);
        assert!(error.contains(reason), "expected {reason:?}, got {error}");
    };
    for name in [BOOTSTRAP, EMBEDDED, LIB] {
        refused(&|apk| drop(apk.entries.remove(name)), name);
    }
    for class in [NATIVE, APPLICATION] {
        refused(&|apk| apk.dex.retain(|name| name != class), class);
    }
    refused(
        &|apk| apk.tools.tree = MockTools::plain("com.example", false).tree,
        "must name exact.android.ExactDeliveryApplication",
    );
    refused(
        &|apk| apk.tools.android_exports.push_str("JNI_OnLoad T 0 1\n"),
        "JNI_OnLoad",
    );
    refused(
        &|apk| apk.tools.android_exports = apk.tools.android_exports.replace("_shown", "_other"),
        "expected",
    );
    refused(
        &|apk| {
            apk.tools
                .android_needed
                .push_str("(NEEDED) Shared library: [libc++_shared.so]\n")
        },
        "libc++_shared.so",
    );
}

#[test]
fn the_packaged_lists_describe_the_packaged_plan() {
    for (name, reason) in [("assets/app.plan", EMBEDDED), ("assets/app.ibc", EMBEDDED)] {
        let mut built = Built::new();
        built.entries.insert(name.into(), b"changed".to_vec());
        let error = built.check(true).unwrap_err();
        assert!(error.contains(reason), "{error}");
        built.entries.remove(name);
        assert!(built.check(true).unwrap_err().contains(reason));
    }
    for binding in ["v1.plan:app.ibc#", "v1.plan:"] {
        let mut built = Built::new();
        built.change(BOOTSTRAP, binding, &format!("{binding}0"));
        let error = built.check(true).unwrap_err();
        assert!(error.contains("features of the packaged plan"), "{error}");
    }
    let mut built = Built::new();
    built
        .entries
        .insert(LIB.into(), b"another library".to_vec());
    let error = built.check(true).unwrap_err();
    assert!(
        error.contains("does not identify the packaged APK"),
        "{error}"
    );
}

#[test]
fn compression_does_not_change_what_identifies_an_apk() {
    let text = b"The license text of a bundled library, a library, a library.";
    let mut deflated = flate2::write::DeflateEncoder::new(vec![], flate2::Compression::best());
    deflated.write_all(text).unwrap();
    let deflated = deflated.finish().unwrap();
    assert!(deflated.len() < text.len());
    let mut crc = flate2::Crc::new();
    crc.update(text);
    let mut entry = Entry {
        name: "assets/ExactNotices.txt",
        method: 8,
        crc: crc.sum(),
        uncompressed_len: text.len(),
        data: &deflated,
    };
    assert_eq!(content(&entry), Ok(Sha256::digest(text).into()));
    entry.crc ^= 1;
    assert!(content(&entry).unwrap_err().contains("CRC-32"));
}

#[test]
fn the_packaged_bootstrap_is_the_apps_own() {
    let mut built = Built::new();
    built.change(BOOTSTRAP, "updates.example/app", "updates.example/other");
    let error = built.check(true).unwrap_err();
    assert!(error.contains("is not the app's delivery.json"), "{error}");

    let built = Built::new();
    let path = built.app.path().join("delivery.json");
    let source = std::fs::read(&path).unwrap();
    let mut source: serde_json::Value = serde_json::from_slice(&source).unwrap();
    source["linked_capabilities"] = serde_json::json!(["scanner"]);
    std::fs::write(&path, source.to_string()).unwrap();
    let error = built.check(true).unwrap_err();
    assert!(error.contains("lacks a capability"), "{error}");
}

#[test]
fn a_release_takes_updates_over_https_from_a_signed_root() {
    let mut built = Built::new();
    built.change(
        BOOTSTRAP,
        "https://updates.example",
        "http://127.0.0.1:8787",
    );
    let error = built.check(true).unwrap_err();
    assert!(error.contains("use https"), "{error}");
    built.cleartext = true;
    let app = built.app.path().join("delivery.json");
    let source = std::fs::read_to_string(&app).unwrap();
    let source = source.replace("https://updates.example", "http://127.0.0.1:8787");
    std::fs::write(app, source).unwrap();
    built.check(true).unwrap();

    let mut built = Built::new();
    built.change(BOOTSTRAP, "channel prod", "channel beta");
    let error = built.check(true).unwrap_err();
    assert!(error.contains(BOOTSTRAP), "{error}");
}

#[test]
fn an_apk_without_delivery_json_holds_nothing_of_updates() {
    let mut built = Built::new();
    assert!(built.check(false).unwrap_err().contains("P9"));
    built.dex.clear();
    assert!(built.check(false).unwrap_err().contains(APPLICATION));
    built.tools = MockTools::plain("com.example", false);
    built.check(false).unwrap();

    let library = crate::tests::elf(crate::PAGE);
    let expected = HybridExpectation {
        manifest: None,
        package: "com.example".into(),
        world: None,
        min_sdk: 29,
        allow_cleartext: false,
    };
    for name in [BOOTSTRAP, EMBEDDED, LIB] {
        let apk = build_zip(
            &[
                ("AndroidManifest.xml", b"manifest", 0),
                ("resources.arsc", b"res", 0),
                ("classes.dex", &minimal_dex("Lcom/example/App;"), 0),
                ("assets/app.plan", minimal_plan_bytes(), 0),
                ("lib/arm64-v8a/libexact_android.so", &library, 0),
                (name, &library, 0),
            ],
            true,
        );
        let options = HybridVerifyOptions::default();
        let error = verify_hybrid_with(&apk, &options, &expected, &built.tools).unwrap_err();
        assert!(error.contains(name) && error.contains("P9"), "{error}");
    }
    let args = ["app.apk", "--expect-delivery"].map(Into::into);
    assert!(parse_verify_hybrid_args(&args, "").unwrap().expect_delivery);
}
