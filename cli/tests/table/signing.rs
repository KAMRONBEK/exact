use super::*;
use sha2::{Digest, Sha256};
use std::path::Path;

pub fn offline_signing() -> [String; 3] {
    let config = br#"{"domain":"example.app","channel":"stable","origin":"https://example.org","target":"ios-arm64","runtime_abi":1,"plan_format":7,"schema_version":1}"#;
    let manifest = br#"{"target":"ios-arm64","runtime_abi":1,"plan_format":7,"grants":[],"linked_capabilities":[],"schema":{"min_read":1,"max_read":1,"writes":1},"assets":{}}"#;
    let dir = Scratch::new(&[("config.json", config), ("next/manifest.json", manifest)]);
    let invoke = |line: &str| {
        let args = line
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>();
        let out = exact_cli::run(&args, &dir.0);
        assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
        let verb = out.verb.clone().unwrap();
        let op = exact_cli::operation(&verb).unwrap();
        for (schema, value) in [
            (exact_cli::schema::input(op), out.receipt.input.clone()),
            (
                exact_cli::schema::output(op),
                serde_json::to_value(&out).unwrap(),
            ),
        ] {
            let errors = validate(&schema, &value);
            assert!(errors.is_empty(), "{errors:?}");
        }
        verb
    };
    let keys = invoke("keys config.json --out private");
    let root = dir.0.join("private/root.pk8");
    std::fs::remove_file(root).unwrap();
    let digest = format!("{:x}", Sha256::digest(manifest));
    let command = format!("sign next/manifest.json --keys private/release --bootstrap private/delivery.json --sha256 {digest} --sequence 1 --commit release-1");
    let sign = invoke(&command);
    let update = dir.0.join("next/update.json");
    let bytes = std::fs::read(&update).unwrap();
    let signed: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(signed["manifest"], std::str::from_utf8(manifest).unwrap());
    std::fs::remove_file(update).unwrap();
    let replay = exact_cli::run(
        &command
            .split_whitespace()
            .map(String::from)
            .collect::<Vec<_>>(),
        &dir.0,
    );
    assert_eq!(replay.findings[0].id, "sign.refused");
    assert!(!dir.0.join("next/update.json").exists());
    invoke("keys config.json --out static --signed-head");
    assert!(!dir.0.join("static/release/timestamp.pk8").exists());
    invoke(&command.replace("private/", "static/"));
    let bytes = std::fs::read(dir.0.join("next/update.json")).unwrap();
    let update: exact_delivery::host::SignedUpdateMetadata =
        serde_json::from_slice(&bytes).unwrap();
    assert!(update.timestamp.is_none());
    let (_, head) = exact_trust::parse_targets(update.targets.as_bytes()).unwrap();
    assert_eq!(
        head.expires_at - head.issued_at,
        exact_trust::DEFAULT_SIGNED_HEAD_MAX_AGE
    );
    let mut host = exact_delivery::host::HostSession::launch_bootstrap_assets_json(
        &std::fs::read(dir.0.join("static/delivery.json")).unwrap(),
        dir.0.join("store"),
        dir.0.clone(),
        b"{}",
        exact_delivery::PriorTermination::Unknown,
    )
    .unwrap();
    assert_eq!(
        host.stage_metadata_json(&bytes, head.issued_at + 2 * 86_400)
            .unwrap()
            .0
            .sequence,
        1
    );
    assert!(host.stage_metadata_json(&bytes, head.expires_at).is_err());
    let renew = invoke("keys renew static/delivery.json --keys static --new-root-key");
    [keys, renew, sign]
}

#[test]
fn a_release_after_two_renewals_passes_push_and_reaches_the_first_install() {
    use exact_delivery::encode_hex;
    let config = br#"{"domain":"example.app","channel":"stable","origin":"http://127.0.0.1:8123/update.json","target":"android-arm64","runtime_abi":1,"plan_format":7,"schema_version":1}"#;
    let state = br#"{"collections":{},"byte_store":{"min_reader_version":1,"written_version":1},"game_save":null}"#;
    let blob = mobile::common::blob(state);
    let manifest = serde_json::json!({
        "target": "android-arm64", "runtime_abi": 1, "plan_format": 7, "grants": [],
        "linked_capabilities": [], "schema": {"min_read": 1, "max_read": 1, "writes": 1},
        "assets": {"evolution.json": blob}
    })
    .to_string();
    let hash = encode_hex(blob.sha256);
    let (prior, next) = (format!("prior/blobs/{hash}"), format!("next/blobs/{hash}"));
    let dir = Scratch::new(&[
        ("config.json", config),
        ("prior/manifest.json", manifest.as_bytes()),
        ("next/manifest.json", manifest.as_bytes()),
        (&prior, state),
        (&next, state),
    ]);
    let run = |line: &str| {
        let args: Vec<_> = line.split_whitespace().map(String::from).collect();
        exact_cli::run(&args, &dir.0)
    };
    let said_so_far = std::cell::RefCell::new(Vec::new());
    let pass = |line: &str| {
        let out = run(line);
        assert_eq!(out.verdict, Verdict::Pass, "{line}: {:?}", out.findings);
        assert!(out.findings.is_empty(), "{line}: {:?}", out.findings);
        let said = serde_json::to_string(&out).unwrap();
        let root = dir.0.to_str().unwrap();
        assert!(!line.contains("keys") || !said.contains(root), "{said}");
        said_so_far.borrow_mut().push(said.into_bytes());
        out
    };
    let digest = format!("{:x}", Sha256::digest(&manifest));
    let sign = |folder: &str| {
        format!("sign {folder}/manifest.json --keys private/release --bootstrap shipped.json --sha256 {digest} --commit r")
    };
    pass("keys config.json --out private");
    std::fs::copy(
        dir.0.join("private/delivery.json"),
        dir.0.join("shipped.json"),
    )
    .unwrap();
    let first = pass(&sign("prior"));
    assert_eq!(first.result["sequence"], 1);
    let kept = pass("keys renew shipped.json --keys private --new-root-key");
    assert!(kept.result["next_sequence"].is_null(), "{}", kept.result);
    let renewed =
        pass("keys renew private/delivery.json --keys private --new-release-keys --signed-head");
    assert_eq!(renewed.result["root_version"], 3);
    assert_eq!(
        renewed.result["release_files"],
        serde_json::json!(["release/roots.json", "release/targets.3.pk8"])
    );
    // Root 3 has new release keys, so it starts its own range.
    let next = 3u64 << 40;
    assert_eq!(renewed.result["next_sequence"], next);
    assert!(
        renewed.text.contains(&format!("takes sequence {next}")),
        "{}",
        renewed.text
    );
    let low = run(&format!("{} --sequence 2", sign("next")));
    assert!(
        low.findings[0]
            .message
            .contains(&format!("Root 3 now opens {next} to")),
        "{}",
        low.findings[0].message
    );
    let signed = run(&sign("next"));
    assert_eq!(signed.verdict, Verdict::Pass, "{:?}", signed.findings);
    assert_eq!(signed.result["sequence"], next);
    let [warning] = &signed.findings[..] else {
        panic!("{:?}", signed.findings)
    };
    assert_eq!(warning.severity, exact_diag::Severity::Warning);
    assert!(
        warning.message.contains("no app falls back"),
        "{}",
        warning.message
    );
    let pair = "--bootstrap shipped.json --recovery prior/update.json --candidate next";
    let check = pass(&format!("push --check {pair}/manifest.json"));
    let expect = check.result["comparison"].as_str().unwrap();
    pass(&format!(
        "push --stage {pair}/update.json --expect {expect} --out stage"
    ));

    let update = std::fs::read(dir.0.join("stage/candidate.json")).unwrap();
    // No key reaches what the commands say or what the feed serves.
    let mut public = said_so_far.take();
    public.push(update.clone());
    for entry in std::fs::read_dir(dir.0.join("stage/blobs")).unwrap() {
        public.push(std::fs::read(entry.unwrap().path()).unwrap());
    }
    let mut keys = 0;
    for folder in ["private", "private/release"] {
        for entry in std::fs::read_dir(dir.0.join(folder)).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|e| e == "pk8") {
                // The seed of an Ed25519 PKCS#8 file follows its 16 bytes of header.
                let seed: [u8; 32] = std::fs::read(path).unwrap()[16..48].try_into().unwrap();
                let hex = encode_hex(seed);
                let listed = format!("{seed:?}").replace(' ', "");
                for form in [&seed[..8], &hex.as_bytes()[..16], &listed.as_bytes()[1..25]] {
                    assert!(!public
                        .iter()
                        .any(|p| p.windows(form.len()).any(|w| w == form)));
                }
                keys += 1;
            }
        }
    }
    assert_eq!(keys, 5);
    let signed: exact_delivery::host::SignedUpdateMetadata =
        serde_json::from_slice(&update).unwrap();
    assert_eq!(signed.root_chain.len(), 2);
    let (_, head) = exact_trust::parse_targets(signed.targets.as_bytes()).unwrap();
    let mut host = exact_delivery::host::HostSession::launch_bootstrap_assets_json(
        &std::fs::read(dir.0.join("shipped.json")).unwrap(),
        dir.0.join("store"),
        dir.0.clone(),
        b"{}",
        exact_delivery::PriorTermination::Unknown,
    )
    .unwrap();
    let day = head.issued_at + 2 * 86_400;
    assert_eq!(
        host.stage_metadata_json(&update, day).unwrap().0.sequence,
        next
    );

    // Without the renewal's record the release would strand this install.
    std::fs::remove_file(dir.0.join("next/update.json")).unwrap();
    let mut roots: Vec<String> =
        serde_json::from_slice(&std::fs::read(dir.0.join("private/roots.json")).unwrap()).unwrap();
    roots.remove(1);
    let record = dir.0.join("private/release/roots.json");
    std::fs::write(record, serde_json::to_vec(&roots).unwrap()).unwrap();
    let refused = run(&sign("next"));
    assert_eq!(refused.findings[0].id, "sign.refused");
    assert!(refused.findings[0]
        .message
        .contains("root 3 does not follow root 1"));
}

#[test]
fn a_check_names_a_root_with_less_than_30_days_left() {
    let pair = mobile::Pair::valid();
    let (out, _) = run(mobile::CHECK, &pair.inputs());
    assert_eq!(out.verdict, Verdict::Pass, "{:?}", out.findings);
    let [warning] = &out.findings[..] else {
        panic!("{:?}", out.findings)
    };
    assert_eq!(warning.severity, exact_diag::Severity::Warning);
    assert!(
        warning
            .message
            .contains("Root 1 runs out in less than a day")
            && warning.message.contains("exact keys renew"),
        "{}",
        warning.message
    );
}

#[test]
fn a_release_signed_before_a_renewal_still_warns() {
    let pair = mobile::Pair::valid();
    let mut files = pair.inputs();
    let shipped = files[0].1;
    assert_eq!(files[0].0, "delivery.json");
    let mut source: serde_json::Value = serde_json::from_slice(shipped).unwrap();
    let text = source["root_text"].as_str().unwrap().to_owned();
    let (_, mut root) = exact_trust::parse_root(text.as_bytes()).unwrap();
    root.version = 2;
    root.expires_at = root.issued_at + 80 * 86_400;
    let renewed = mobile::common::Fixture::new().sign(&exact_trust::serialize_root(&root));
    source["root_version"] = 2.into();
    source["root_text"] = String::from_utf8(renewed).unwrap().into();
    let source = source.to_string();
    files[0].1 = source.as_bytes();
    files.push(("shipped.json", shipped));
    let against = |line: &str| line.replace("delivery.json", "shipped.json");

    // The release is not signed yet, and will be under root 2.
    let (check, _) = run(&against(mobile::CHECK), &files);
    assert_eq!(check.verdict, Verdict::Pass, "{:?}", check.findings);
    assert!(check.findings.is_empty(), "{:?}", check.findings);

    let expect = check.result["comparison"].as_str().unwrap();
    let stage = format!("{} --expect {expect}", against(mobile::STAGE));
    let (stage, _) = run(&stage, &files);
    assert_eq!(stage.verdict, Verdict::Pass, "{:?}", stage.findings);
    let [warning] = &stage.findings[..] else {
        panic!("{:?}", stage.findings)
    };
    assert!(
        warning.message.contains("signed under root 1")
            && warning.message.contains("delivery.json has root 2"),
        "{}",
        warning.message
    );

    // A later version that another key signed is no renewal, and is not called one.
    let (_, mut root) = exact_trust::parse_root(text.as_bytes()).unwrap();
    root.version = 2;
    root.expires_at = root.issued_at + 80 * 86_400;
    let key = ring::signature::Ed25519KeyPair::from_seed_unchecked(&[8; 32]).unwrap();
    use ring::signature::KeyPair;
    let public_key = key.public_key().as_ref().try_into().unwrap();
    root.root.keys = vec![exact_trust::PublicKeyEntry {
        key_id: exact_trust::key_id(&public_key),
        public_key,
    }];
    let other = mobile::common::sign_with(&key, &exact_trust::serialize_root(&root));
    let mut unrelated: serde_json::Value = serde_json::from_slice(shipped).unwrap();
    unrelated["root_version"] = 2.into();
    unrelated["root_text"] = String::from_utf8(other).unwrap().into();
    let unrelated = unrelated.to_string();
    files[0].1 = unrelated.as_bytes();
    let (check, _) = run(&against(mobile::CHECK), &files);
    let expect = check.result["comparison"].as_str().unwrap();
    let stage = format!("{} --expect {expect}", against(mobile::STAGE));
    for out in [&check, &run(&stage, &files).0] {
        let [warning] = &out.findings[..] else {
            panic!("{:?}", out.findings)
        };
        assert!(
            warning
                .message
                .contains("no signatures were found that lead to it from root 1"),
            "{}",
            warning.message
        );
    }
}

/// A release stream for checking, signing and staging updates.
struct Feed {
    dir: Scratch,
    digest: String,
}

impl Feed {
    fn new() -> Self {
        let config = br#"{"domain":"example.app","channel":"stable","origin":"https://example.org/update.json","target":"android-arm64","runtime_abi":1,"plan_format":7,"schema_version":1}"#;
        let state = br#"{"collections":{},"byte_store":{"min_reader_version":1,"written_version":1},"game_save":null}"#;
        let blob = mobile::common::blob(state);
        let manifest = serde_json::json!({
            "target": "android-arm64", "runtime_abi": 1, "plan_format": 7, "grants": [],
            "linked_capabilities": [], "schema": {"min_read": 1, "max_read": 1, "writes": 1},
            "assets": {"evolution.json": blob}
        })
        .to_string();
        let dir = Scratch::new(&[("config.json", config)]);
        let hash = exact_delivery::encode_hex(blob.sha256);
        for folder in ["one", "two", "three"] {
            std::fs::create_dir_all(dir.0.join(folder).join("blobs")).unwrap();
            std::fs::write(dir.0.join(folder).join("manifest.json"), &manifest).unwrap();
            std::fs::write(dir.0.join(folder).join("blobs").join(&hash), state).unwrap();
        }
        let digest = format!("{:x}", Sha256::digest(&manifest));
        let feed = Self { dir, digest };
        feed.pass("keys config.json --out private --signed-head");
        feed.copy("private/delivery.json", "shipped.json");
        feed
    }

    fn run(&self, line: &str) -> Envelope {
        let args: Vec<_> = line.split_whitespace().map(String::from).collect();
        exact_cli::run(&args, &self.dir.0)
    }

    fn pass(&self, line: &str) -> Envelope {
        let out = self.run(line);
        assert_eq!(out.verdict, Verdict::Pass, "{line}: {:?}", out.findings);
        out
    }

    fn copy(&self, from: &str, to: &str) {
        std::fs::copy(self.dir.0.join(from), self.dir.0.join(to)).unwrap();
    }

    fn renew(&self, times: usize) {
        for _ in 0..times {
            self.pass("keys renew private/delivery.json --keys private");
        }
    }

    fn sign(&self, folder: &str, bootstrap: &str, sequence: u32) {
        let digest = &self.digest;
        self.pass(&format!("sign {folder}/manifest.json --keys private/release --bootstrap {bootstrap} --sha256 {digest} --sequence {sequence} --commit r"));
    }

    fn check(&self, recovery: &str, candidate: &str) -> Envelope {
        self.pass(&format!("push --check --bootstrap shipped.json --recovery {recovery}/update.json --candidate {candidate}/manifest.json"))
    }

    fn stage(&self, recovery: &str, candidate: &str) -> Envelope {
        let check = self.check(recovery, candidate);
        let expect = check.result["comparison"].as_str().unwrap();
        self.run(&format!("push --stage --bootstrap shipped.json --recovery {recovery}/update.json --candidate {candidate}/update.json --expect {expect} --out stage"))
    }
}

/// What the refusal tells the operator of a stream that is above the range of its root.
#[test]
fn a_stream_above_its_range_goes_on_once_the_binary_names_its_last_release() {
    let feed = Feed::new();
    let date = 20_270_101_120_000u64;
    let floor = |floor: u64| {
        let path = feed.dir.0.join("shipped.json");
        let mut app: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        app["targets_seq_floor"] = floor.into();
        std::fs::write(path, app.to_string()).unwrap();
    };
    let sign = |folder: &str| {
        let digest = &feed.digest;
        feed.run(&format!("sign {folder}/manifest.json --keys private/release --bootstrap shipped.json --sha256 {digest} --commit r"))
    };
    let take = |folder: &str| {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        exact_delivery::host::HostSession::launch_bootstrap_assets_json(
            &std::fs::read(feed.dir.0.join("shipped.json")).unwrap(),
            feed.dir.0.join("store"),
            feed.dir.0.clone(),
            b"{}",
            exact_delivery::PriorTermination::Unknown,
        )
        .unwrap()
        .stage_metadata_json(
            &std::fs::read(feed.dir.0.join(folder).join("update.json")).unwrap(),
            now.unwrap().as_secs(),
        )
        .unwrap()
        .0
        .sequence
    };
    floor(date - 1);
    assert_eq!(sign("one").result["sequence"], date);
    assert_eq!(take("one"), date);
    floor(0);
    let refused = sign("two");
    assert!(
        refused.findings[0]
            .message
            .contains(&format!("\"targets_seq_floor\": {date}")),
        "{:?}",
        refused.findings
    );

    floor(date);
    assert_eq!(sign("two").result["sequence"], date + 1);
    let staged = feed.stage("one", "two");
    assert_eq!(staged.verdict, Verdict::Pass, "{:?}", staged.findings);
    assert_eq!(take("two"), date + 1);

    // An app that was built without the floor takes neither.
    floor(0);
    let refused = feed.stage("one", "two");
    let message = &refused.findings[0].message;
    assert_ne!(refused.verdict, Verdict::Pass, "{message}");
    assert!(
        message.contains(&format!("has sequence {}", date + 1))
            && message.contains("takes none from 2199023255552"),
        "{message}"
    );
}

#[test]
fn a_renewal_beside_no_signed_release_leaves_the_next_number_to_the_signer() {
    let feed = Feed::new();
    let out = feed.pass("keys renew private/delivery.json --keys private --new-release-keys");
    assert!(out.result["next_sequence"].is_null(), "{}", out.result);
    assert!(
        out.text.contains("chooses the next sequence") && !out.text.contains("takes sequence"),
        "{}",
        out.text
    );
}

#[test]
fn staging_refuses_a_chain_that_installed_apps_refuse_or_cannot_follow() {
    let feed = Feed::new();
    let refused = |recovery: &str, candidate: &str, reason: &str| {
        let out = feed.stage(recovery, candidate);
        let message = &out.findings[0].message;
        assert!(
            out.verdict != Verdict::Pass && message.contains(reason),
            "{message}"
        );
        assert!(!feed.dir.0.join("stage").exists());
    };
    feed.sign("one", "shipped.json", 1);
    feed.renew(16);
    feed.sign("two", "shipped.json", 2);
    // The host counts the roots before it leaves out the ones an app already has.
    let path = feed.dir.0.join("two/update.json");
    let good = std::fs::read(&path).unwrap();
    let mut update: serde_json::Value = serde_json::from_slice(&good).unwrap();
    let shipped = std::fs::read(feed.dir.0.join("shipped.json")).unwrap();
    let shipped: serde_json::Value = serde_json::from_slice(&shipped).unwrap();
    let chain = update["root_chain"].as_array_mut().unwrap();
    chain.insert(0, shipped["root_text"].clone());
    std::fs::write(&path, update.to_string()).unwrap();
    refused("one", "two", "names 17 roots");
    let host = |name: &str| {
        let bytes = std::fs::read(feed.dir.0.join("two/update.json")).unwrap();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        exact_delivery::host::HostSession::launch_bootstrap_assets_json(
            &std::fs::read(feed.dir.0.join("shipped.json")).unwrap(),
            feed.dir.0.join(name),
            feed.dir.0.clone(),
            b"{}",
            exact_delivery::PriorTermination::Unknown,
        )
        .unwrap()
        .stage_metadata_json(&bytes, now.unwrap().as_secs())
        .map(|(id, _)| id.sequence)
        .map_err(|error| error.to_string())
    };
    assert!(host("long").unwrap_err().contains("ChainTooLong"));
    std::fs::write(&path, &good).unwrap();
    assert_eq!(host("good"), Ok(2));
    // With one more root no chain starts at root 2, whichever release came before.
    feed.renew(1);
    feed.sign("three", "private/delivery.json", 3);
    for recovery in ["one", "two"] {
        refused(
            recovery,
            "three",
            "hold root 1. These installs need a new binary",
        );
    }
    assert_eq!(feed.stage("one", "two").verdict, Verdict::Pass);
}

#[test]
fn a_check_after_two_renewals_follows_the_list_to_the_root_of_the_app() {
    let feed = Feed::new();
    feed.sign("one", "shipped.json", 1);
    feed.renew(2);
    feed.copy("private/delivery.json", "delivery.json");
    let check = "push --check --bootstrap shipped.json --recovery one/update.json --candidate two/manifest.json";
    let out = feed.pass(check);
    let [warning] = &out.findings[..] else {
        panic!("{:?}", out.findings)
    };
    assert!(
        warning
            .message
            .contains("has root 3, and no signatures were found")
            && warning.message.contains("--keys"),
        "{}",
        warning.message
    );
    let out = feed.pass(&format!("{check} --keys private/release"));
    assert!(out.findings.is_empty(), "{:?}", out.findings);
}

#[test]
fn a_renewal_does_not_print_the_keys_folder() {
    let feed = Feed::new();
    let keys = feed.dir.0.join("private");
    let keys = keys.to_str().unwrap();
    let out = feed.pass(&format!(
        "keys renew shipped.json --keys {keys} --new-root-key"
    ));
    let said = format!("{} {}", out.text, out.result);
    assert!(said.contains("delivery.json"), "{said}");
    assert!(!said.contains(feed.dir.0.to_str().unwrap()), "{said}");
}

pub(super) fn expired_first_root(dir: &std::path::Path) -> exact_delivery::DeliveryBootstrap {
    use exact_delivery::DeliveryBootstrap;
    use exact_trust::{encode_envelope, key_id, serialize_root, SignatureEntry};
    use ring::signature::{Ed25519KeyPair, KeyPair};
    // The same root, made 91 days ago.
    let bytes = std::fs::read(dir.join("private/delivery.json")).unwrap();
    let (mut old, mut root) = DeliveryBootstrap::parse_for_launch(&bytes).unwrap();
    root.issued_at -= 91 * 86_400;
    root.expires_at -= 91 * 86_400;
    let key = std::fs::read(dir.join("private/root.pk8")).unwrap();
    let key = Ed25519KeyPair::from_pkcs8(&key).unwrap();
    let text = serialize_root(&root);
    let signature = SignatureEntry {
        key_id: key_id(key.public_key().as_ref().try_into().unwrap()),
        signature: key.sign(text.as_bytes()).as_ref().try_into().unwrap(),
    };
    old.root_text = encode_envelope(&text, &[signature]);
    for name in ["delivery.json", "private/delivery.json"] {
        std::fs::write(dir.join(name), serde_json::to_vec(&old).unwrap()).unwrap();
    }
    let list = serde_json::to_vec(&[&old.root_text]).unwrap();
    for name in ["private/roots.json", "private/release/roots.json"] {
        std::fs::write(dir.join(name), &list).unwrap();
    }
    old
}

#[test]
fn a_mac_push_from_a_source_whose_root_ran_out_names_the_renewed_file() {
    use exact_delivery::MAC_HOST;
    let config = serde_json::json!({
        "domain": "example.app", "channel": "stable", "origin": "https://example.org/update.json",
        "target": "macos-arm64", "runtime_abi": 1, "plan_format": 7, "schema_version": 1
    });
    let app = br#"{"app":{"id":"example.app","name":"Notes"},"host":{"macos":{}}}"#;
    let dir = Scratch::new(&[
        ("config.json", config.to_string().as_bytes()),
        ("app.json", app),
        (
            "app.contract",
            b"component App:\n  view:\n    text \"Hello\"\n",
        ),
    ]);
    let run = |line: &str| {
        let args: Vec<_> = line.split_whitespace().map(String::from).collect();
        exact_cli::run(&args, &dir.0)
    };
    assert_eq!(run("keys config.json --out private").verdict, Verdict::Pass);
    let mut old = expired_first_root(&dir.0);
    old.linked_capabilities.insert(MAC_HOST.into());
    std::fs::write(
        dir.0.join("shipped.json"),
        serde_json::to_vec(&old).unwrap(),
    )
    .unwrap();
    let renewed = run("keys renew delivery.json --keys private");
    assert_eq!(renewed.verdict, Verdict::Pass, "{:?}", renewed.findings);

    for rest in ["--check", "--sequence 1 --commit r --out origin"] {
        let out = run(&format!(
            "push macos --against shipped.json --keys private/release {rest}"
        ));
        let message = &out.findings[0].message;
        assert!(
            message.contains("root 1 in delivery.json of the app has run out")
                && message.contains("root 2")
                && message.contains("beside the root key. Copy it over delivery.json in the app"),
            "{message}"
        );
    }
    assert!(!dir.0.join("origin").exists());
    // With the file in place the push gets past this, and off a Mac stops at the build.
    std::fs::copy(
        dir.0.join("private/delivery.json"),
        dir.0.join("delivery.json"),
    )
    .unwrap();
    if !cfg!(target_os = "macos") {
        let out = run("push macos --against shipped.json --keys private/release --check");
        let message = &out.findings[0].message;
        assert!(message.contains("build the update on macOS"), "{message}");
    }
}

#[test]
fn a_release_under_an_older_root_than_the_app_has_warns_at_once() {
    missed_transfer("");
}

#[test]
fn a_signer_that_missed_replaced_release_keys_can_retry() {
    missed_transfer("--new-release-keys");
}

fn missed_transfer(option: &str) {
    let config = br#"{"domain":"example.app","channel":"stable","origin":"https://example.org","target":"ios-arm64","runtime_abi":1,"plan_format":7,"schema_version":1}"#;
    let manifest = br#"{"target":"ios-arm64","runtime_abi":1,"plan_format":7,"grants":[],"linked_capabilities":[],"schema":{"min_read":1,"max_read":1,"writes":1},"assets":{}}"#;
    let dir = Scratch::new(&[("config.json", config), ("next/manifest.json", manifest)]);
    let run = |line: &str| {
        let args: Vec<_> = line.split_whitespace().map(String::from).collect();
        let out = exact_cli::run(&args, &dir.0);
        assert_eq!(out.verdict, Verdict::Pass, "{line}: {:?}", out.findings);
        out
    };
    let copy = |from: &str, to: &str| std::fs::copy(dir.0.join(from), dir.0.join(to)).unwrap();
    run("keys config.json --out private");
    copy("private/delivery.json", "shipped.json");
    std::fs::create_dir(dir.0.join("signer")).unwrap();
    for name in ["roots.json", "targets.pk8", "timestamp.pk8", "sequence"] {
        copy(
            &format!("private/release/{name}"),
            &format!("signer/{name}"),
        );
    }
    let digest = format!("{:x}", Sha256::digest(manifest));
    let sign = |seq| {
        let folder = format!("out{seq}");
        std::fs::create_dir(dir.0.join(&folder)).unwrap();
        copy("next/manifest.json", &format!("{folder}/manifest.json"));
        run(&format!("sign {folder}/manifest.json --keys signer --bootstrap shipped.json --sha256 {digest} --commit r{seq}"))
    };
    for seq in 1..=2 {
        let renewal = run(&format!(
            "keys renew private/delivery.json --keys private {option}"
        ));
        copy("private/delivery.json", "delivery.json");
        let out = sign(seq);
        let message = &out.findings[0].message;
        let reason = if seq == 1 {
            "signed under root 1"
        } else {
            "no signatures"
        };
        assert!(
            message.contains(reason)
                && message.contains("roots.json")
                && message.contains("--keys")
                && message.contains("private release keys")
                && message.contains("without --sequence")
                && message.contains("new output folder"),
            "{message}"
        );
        if seq == 2 {
            for file in renewal.result["release_files"].as_array().unwrap() {
                let file = Path::new(file.as_str().unwrap());
                let inside = file.strip_prefix("release").unwrap();
                let [from, to] = [
                    Path::new("private").join(file),
                    Path::new("signer").join(inside),
                ];
                std::fs::copy(dir.0.join(from), dir.0.join(to)).unwrap();
            }
        }
    }
    // New release keys start a range, which has a warning of its own.
    let out = sign(3);
    let warnings: Vec<_> = out.findings.iter().map(|f| &f.message).collect();
    match warnings[..] {
        [] => assert_eq!(option, ""),
        [warning] => assert!(
            !option.is_empty() && warning.contains("starts a new range"),
            "{warning}"
        ),
        _ => panic!("{warnings:?}"),
    }
}

#[test]
fn a_built_mac_file_renews_to_one_that_a_build_accepts() {
    use exact_apple_tool::build::delivery::record_mac_host;
    use exact_delivery::DeliveryBootstrap;
    use exact_module_schema::local::Release;
    let module = format!("{}ab", Release::CAPABILITY_PREFIX);
    let config = serde_json::json!({
        "domain": "example.app", "channel": "stable", "origin": "https://example.org",
        "target": "macos-arm64", "runtime_abi": 1, "plan_format": 7, "schema_version": 1,
        "linked_capabilities": ["scanner", &module]
    });
    let dir = Scratch::new(&[("config.json", config.to_string().as_bytes())]);
    let run = |line: &str| {
        let args: Vec<_> = line.split_whitespace().map(String::from).collect();
        let out = exact_cli::run(&args, &dir.0);
        assert_eq!(out.verdict, Verdict::Pass, "{line}: {:?}", out.findings);
    };
    let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
    let build = |file: &str| {
        let bytes = std::fs::read(dir.0.join(file)).unwrap();
        record_mac_host(&bytes, ["field"], &dir.0, (&plan, b"plan"), b"").unwrap()
    };
    run("keys config.json --out private");
    std::fs::write(dir.0.join("built.json"), build("private/delivery.json")).unwrap();
    run("keys renew built.json --keys private");
    let (app, _) = DeliveryBootstrap::parse_for_launch(&build("private/delivery.json")).unwrap();
    assert_eq!(app.root_version, 2);
    assert!(app.linked_capabilities.contains("scanner"));
    assert!(!app.linked_capabilities.contains(&module));
}

#[test]
fn a_refused_renewal_names_a_help_command_that_runs_as_typed() {
    let (refused, _) = run("exact keys renew delivery.json --keys private", &[]);
    let help = "exact keys renew --help";
    let fix = serde_json::to_string(&refused.findings[0]).unwrap();
    assert!(
        fix.contains(r#"["exact","keys","renew","--help"]"#),
        "{fix}"
    );
    assert_eq!(run(help, &[]).0.verdict, Verdict::Pass);
}

#[test]
fn an_old_tab_bar_takes_text_without_a_new_reader() {
    tab_update(false, true);
    tab_update(false, false);
}

#[test]
fn an_old_tab_bar_refuses_a_replacement_icon_by_name() {
    tab_update(true, true);
}

fn tab_update(replace: bool, page_reader: bool) {
    use exact_delivery::{
        encode_hex,
        prepare::{IOS_PICTURES, IOS_RELEASE_ICONS},
    };
    use mobile::common::blob;
    use std::fs;

    let source = r#"routes nav:
  tab home "/"
  tab saved "/saved"
component App:
  action pick(name: string):
    nav = select(nav, name)
  view:
    row role="tablist":
      button role="tab" press=pick("home"):
        image "assets/mark.png" alt=""
        text "Home"
      button role="tab" press=pick("saved"):
        image "symbol:star" alt=""
        text "Saved"
"#;
    let old = contract::compile(source).unwrap().encode();
    let new = contract::compile(&source.replace("Saved", "Bookmarks")).unwrap();
    let built = exact_apple_tool::build::delivery::ios_needs(&new);
    let new = new.encode();
    let mut shipped = built.clone();
    assert!(shipped.remove(IOS_RELEASE_ICONS));
    if !page_reader {
        assert!(shipped.remove(IOS_PICTURES));
    }
    let config = serde_json::json!({
        "domain":"example.app", "channel":"stable", "origin":"https://updates.example/live/ios.json",
        "target":"ios-arm64", "runtime_abi":1, "plan_format":7, "schema_version":1,
        "linked_capabilities": shipped
    }).to_string();
    let feed = Feed {
        dir: Scratch::new(&[
            ("config.json", config.as_bytes()),
            ("fleet.json", br#"[{"route":"ios","bootstrap":"shipped.json","recovery":"prior/update.json"}]"#),
            ("set.json", br#"{"fleet":"fleet.json","changes":[{"route":"ios","candidate":"next/update.json"}],"exclude":[]}"#)
        ]),
        digest: String::new(),
    };
    feed.pass("keys config.json --out private");
    feed.copy("private/delivery.json", "shipped.json");
    let root = &feed.dir.0;
    let state = br#"{"collections":{},"byte_store":{"min_reader_version":1,"written_version":1},"game_save":null}"#;
    let prepare = |folder: &str,
                   plan: &[u8],
                   caps: &std::collections::BTreeSet<String>,
                   icon: bool| {
        let dir = root.join(folder);
        fs::create_dir_all(dir.join("blobs")).unwrap();
        let mut assets = serde_json::json!({});
        let mut put = |name: &str, bytes: &[u8]| {
            let file = blob(bytes);
            fs::write(dir.join("blobs").join(encode_hex(file.sha256)), bytes).unwrap();
            assets[name] = serde_json::json!(file);
        };
        put("evolution.json", state);
        put("hello.plan", plan);
        if icon {
            put("assets/mark.png", b"blue");
        }
        let manifest = serde_json::json!({
            "target":"ios-arm64","runtime_abi":1,"plan_format":7,"grants":[],
            "linked_capabilities":caps,"schema":{"min_read":1,"max_read":1,"writes":1},"assets":assets
        }).to_string();
        fs::write(dir.join("manifest.json"), &manifest).unwrap();
        format!("{:x}", Sha256::digest(&manifest))
    };
    let sign = |folder: &str, build: &str, digest: &str| {
        feed.pass(&format!("sign {folder}/manifest.json --keys private/release --bootstrap {build}.json --sha256 {digest} --commit r"));
    };
    sign("prior", "shipped", &prepare("prior", &old, &shipped, false));
    let pair = "--bootstrap shipped.json --recovery prior/update.json --candidate next";
    #[cfg(unix)]
    let set = "push --set set.json --out origin";
    let digest = prepare("next", &new, &built, replace);
    if replace {
        let mut boot: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("shipped.json")).unwrap()).unwrap();
        boot["linked_capabilities"] = serde_json::json!(built);
        fs::write(root.join("new.json"), boot.to_string()).unwrap();
        sign("next", "new", &digest);
        for command in [
            format!("push --check {pair}/manifest.json"),
            format!("push --stage {pair}/update.json --expect {digest} --out stage"),
            #[cfg(unix)]
            format!("{set} --check"),
            #[cfg(unix)]
            format!("{set} --publish --expect {digest}"),
        ] {
            let out = feed.run(&command);
            assert_eq!(out.verdict, Verdict::Findings, "{command}");
            let message = &out.findings[0].message;
            assert!(
                message.contains("assets/mark.png") && message.contains(IOS_RELEASE_ICONS),
                "{command}: {message}"
            );
        }
        return;
    }
    // Checking and signing again helps only if the picture reader is all that is missing.
    for (other, advised) in [(None, true), (Some("host.ios.v1.other"), false)] {
        let mut listed = built.clone();
        listed.extend(other.map(String::from));
        let digest = prepare("next", &new, &listed, false);
        let mut boot: serde_json::Value =
            serde_json::from_slice(&fs::read(root.join("shipped.json")).unwrap()).unwrap();
        boot["linked_capabilities"] = serde_json::json!(listed);
        fs::write(root.join("new.json"), boot.to_string()).unwrap();
        sign("next", "new", &digest);
        let out = feed.run(&format!(
            "push --stage {pair}/update.json --expect {digest} --out stage"
        ));
        fs::remove_file(root.join("next/update.json")).unwrap();
        assert_eq!(out.verdict, Verdict::Findings);
        let message = &out.findings[0].message;
        assert_eq!(message.contains("exact push --check"), advised, "{message}");
        assert!(
            message.contains(other.unwrap_or("host.ios.v1.")),
            "{message}"
        );
    }
    prepare("next", &new, &built, false);
    let receipt = feed.check("prior", "next");
    sign(
        "next",
        "shipped",
        receipt.result["manifest_sha256"].as_str().unwrap(),
    );
    let expect = receipt.result["comparison"].as_str().unwrap();
    feed.pass(&format!(
        "push --stage {pair}/update.json --expect {expect} --out stage"
    ));
    #[cfg(unix)]
    {
        let receipt = feed.pass(&format!("{set} --check"));
        let expected = receipt.result["comparison"].as_str().unwrap();
        feed.pass(&format!("{set} --publish --expect {expected}"));
    }
}
