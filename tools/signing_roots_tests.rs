use super::*;
use exact_delivery::host::HostSession;
use exact_delivery::{encode_hex, PriorTermination};

const CONFIG: &str = r#"{"domain":"example.app","channel":"stable","origin":"https://example.com","target":"ios-arm64","runtime_abi":1,"plan_format":7,"schema_version":1}"#;
const MANIFEST: &str = r#"{"target":"ios-arm64","runtime_abi":1,"plan_format":7,"grants":[],"linked_capabilities":[],"schema":{"min_read":1,"max_read":1,"writes":1},"assets":{}}"#;
const NOW: u64 = 100 * DAY;

/// The folder that `exact keys` made, and the delivery.json of each root, oldest first.
struct Stream {
    temp: tempfile::TempDir,
    builds: Vec<Vec<u8>>,
}

impl Stream {
    fn new(signed_head: bool) -> Self {
        let temp = tempfile::tempdir().unwrap();
        fs::write(temp.path().join("config.json"), CONFIG).unwrap();
        let mut stream = Self {
            temp,
            builds: vec![],
        };
        let config = stream.temp.path().join("config.json");
        keys(&stream.dir(), &config, NOW, signed_head).unwrap();
        stream.keep();
        stream
    }

    fn dir(&self) -> PathBuf {
        self.temp.path().join("private")
    }

    fn keep(&mut self) {
        self.builds
            .push(fs::read(self.dir().join("delivery.json")).unwrap());
    }

    fn try_renew(&self, build: usize, change: Change, now: u64) -> Result<Renewal> {
        let given = self.temp.path().join("given.json");
        fs::write(&given, &self.builds[build])?;
        renew(&self.dir(), &given, change, now)
    }

    fn renew(&mut self, change: Change, now: u64) -> Renewal {
        let renewal = self.try_renew(self.builds.len() - 1, change, now).unwrap();
        self.keep();
        renewal
    }

    /// Signs with the sequence that the signer chooses.
    fn sign(&self, build: usize, now: u64) -> Result<SignedUpdateMetadata> {
        self.sign_as(build, None, now)
    }

    fn sign_as(&self, build: usize, seq: Option<u64>, now: u64) -> Result<SignedUpdateMetadata> {
        let release = self.dir().join("release");
        let build = &self.builds[build];
        let signed = sign_manifest(&release, build, MANIFEST.into(), seq, "r", now, None)?;
        Ok(serde_json::from_slice(&signed.update)?)
    }

    /// A fresh install of the binary that holds this root.
    fn install(&self, build: usize) -> Install {
        let store = tempfile::tempdir().unwrap();
        let host = HostSession::launch_bootstrap_assets_json(
            &self.builds[build],
            store.path().join("store"),
            store.path().to_owned(),
            b"{}",
            PriorTermination::Unknown,
        )
        .unwrap();
        Install {
            host,
            _store: store,
        }
    }

    fn record(&self) -> Vec<String> {
        serde_json::from_slice(&fs::read(self.dir().join(RECORD)).unwrap()).unwrap()
    }

    /// Replaces the record of the signing machine only.
    fn hand_over(&self, roots: &[String]) {
        let path = self.dir().join("release").join(RECORD);
        fs::write(path, serde_json::to_vec(roots).unwrap()).unwrap();
    }
}

struct Install {
    host: HostSession,
    _store: tempfile::TempDir,
}

impl Install {
    fn take(
        &mut self,
        update: &SignedUpdateMetadata,
        now: u64,
    ) -> std::result::Result<u64, String> {
        self.host
            .stage_metadata_json(&serde_json::to_vec(update).unwrap(), now)
            .map(|(id, _)| id.sequence)
            .map_err(|e| e.to_string())
    }
}

fn change(text: &str) -> Change {
    Change {
        signed_head: text.contains("head"),
        root_key: text.contains("root"),
        release_keys: text.contains("release"),
    }
}

fn sequence(update: &SignedUpdateMetadata) -> u64 {
    parse_targets(update.targets.as_bytes()).unwrap().1.sequence
}

/// The text of a refusal, which a log can keep, so it must not say where the keys are.
fn why<T>(result: Result<T>) -> String {
    match result {
        Ok(_) => panic!("expected a refusal"),
        Err(error) => {
            let error = error.to_string();
            let temp = std::env::temp_dir();
            assert!(!error.contains(temp.to_str().unwrap()), "{error}");
            error
        }
    }
}

#[test]
fn every_installed_root_reaches_the_newest_after_any_change() {
    for changes in [
        ["", "root"],
        ["root", ""],
        ["root release", "root head"],
        ["head", "release"],
        ["release", "root release head"],
    ] {
        let mut stream = Stream::new(false);
        // Each root has run out when the next one is made, and the first key file is kept.
        for (n, text) in changes.iter().enumerate() {
            stream.renew(change(text), NOW + (n as u64 + 1) * 91 * DAY);
        }
        let now = NOW + 183 * DAY;
        let update = stream.sign(0, now).unwrap();
        let seq = sequence(&update);
        assert_eq!(update.root_chain, stream.record()[1..]);
        assert_eq!(
            update.timestamp.is_none(),
            changes.concat().contains("head"),
            "{changes:?}"
        );
        let mut first = stream.install(0);
        for build in 0..3 {
            assert_eq!(
                stream.install(build).take(&update, now),
                Ok(seq),
                "{changes:?}"
            );
        }
        assert_eq!(first.take(&update, now), Ok(seq));
        // The app now holds root 3, and the next release repeats the chain.
        let next = stream.sign(2, now + 60).unwrap();
        assert_eq!(first.take(&next, now + 60), Ok(seq + 1));

        let published = [
            serde_json::to_string(&update).unwrap(),
            String::from_utf8(stream.builds.concat()).unwrap(),
            stream.record().concat(),
        ]
        .concat();
        for dir in [stream.dir(), stream.dir().join("release")] {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().is_some_and(|e| e == "pk8") {
                    // The seed of an Ed25519 PKCS#8 file follows its 16 bytes of header.
                    let bytes = fs::read(&path).unwrap();
                    assert!(!published.contains(&encode_hex(bytes[16..48].try_into().unwrap())));
                }
            }
        }
    }
}

#[test]
fn an_installed_app_refuses_a_broken_chain() {
    let mut stream = Stream::new(true);
    for text in ["root", "", ""] {
        stream.renew(change(text), NOW + 60);
    }
    let now = NOW + 120;
    let good = stream.sign(0, now).unwrap();
    let [two, three, four] = <[String; 3]>::try_from(good.root_chain.clone()).unwrap();
    // Root 2 of another stream with the same name, so the installed root did not sign it.
    let mut other = Stream::new(true);
    other.renew(Change::default(), NOW + 60);
    let forged = other.record().remove(1);
    for (build, chain, reason) in [
        (0, vec![], "InsufficientSignatures"),
        (0, vec![&three, &four], "VersionJump"),
        (0, vec![&two, &four], "VersionJump"),
        (0, vec![&two, &three, &two], "VersionJump"),
        (2, vec![&two], "VersionJump"),
        (0, vec![&forged, &three, &four], "InsufficientSignatures"),
    ] {
        let mut update = good.clone();
        update.root_chain = chain.into_iter().cloned().collect();
        if update.root_chain.is_empty() {
            // Nothing leads to the key that signed this release.
            stream.renew(change("release"), NOW + 60);
            update = stream.sign(0, now).unwrap();
            update.root_chain.clear();
        }
        let refusal = stream.install(build).take(&update, now).unwrap_err();
        assert!(refusal.contains(reason), "{reason}: {refusal}");
    }
    let end = NOW + 60 + MAX_SIGNED_HEAD_AGE;
    assert!(stream
        .install(0)
        .take(&good, end)
        .unwrap_err()
        .contains("RootExpired"));
}

#[test]
fn the_signer_refuses_what_an_installed_app_could_not_follow() {
    let mut stream = Stream::new(true);
    stream.renew(change("root"), NOW + 60);
    stream.renew(change("release"), NOW + 60);
    let record = stream.record();
    let release = stream.dir().join("release");
    let now = NOW + 120;
    let refused = |build: usize, now: u64, reason: &str| {
        let error = why(stream.sign(build, now));
        assert!(error.contains(reason), "{reason}: {error}");
    };
    stream.hand_over(&[record[0].clone(), record[2].clone()]);
    refused(0, now, "root 3 does not follow root 1");
    let mut other = Stream::new(true);
    other.renew(Change::default(), NOW + 60);
    stream.hand_over(&[record[0].clone(), other.record().remove(1)]);
    refused(0, now, "root 2 does not follow root 1");
    stream.hand_over(&record[1..]);
    refused(0, now, "lacks root 1");
    stream.hand_over(&record[..2]);
    refused(2, now, "ends at root 2");
    fs::remove_file(release.join(RECORD)).unwrap();
    refused(2, now, "roots.json is missing");

    stream.hand_over(&record);
    let key = release.join("targets.3.pk8");
    let aside = stream.temp.path().join("aside");
    fs::rename(&key, &aside).unwrap();
    refused(0, now, "lacks a targets key");
    fs::rename(&aside, &key).unwrap();
    refused(0, NOW + 60 + MAX_SIGNED_HEAD_AGE, "Root 3 has run out");
    refused(0, NOW - DAY, "FutureTimestamp");
    // No refusal used the sequence.
    stream.sign(0, now).unwrap();
}

#[test]
fn a_renewal_never_makes_a_second_root_of_one_version() {
    let mut stream = Stream::new(true);
    let (outer, inner) = (
        stream.dir().join(RECORD),
        stream.dir().join("release").join(RECORD),
    );
    let first = fs::read(&outer).unwrap();
    stream.renew(change("root"), NOW + 60);
    let second = fs::read(&outer).unwrap();
    // The app's file can be older than the newest root. The renewal still continues the record.
    assert_eq!(
        stream
            .try_renew(0, Change::default(), NOW + 60)
            .unwrap()
            .version,
        3
    );
    stream.keep();
    let third = fs::read(&outer).unwrap();
    // One lost copy does no harm.
    fs::remove_file(&outer).unwrap();
    assert_eq!(
        stream
            .try_renew(0, Change::default(), NOW + 60)
            .unwrap()
            .version,
        4
    );

    for (record, build, reason) in [
        (Some(&first), 0, "root.2.pk8 exists"),
        (Some(&second), 1, "has root 4"),
        (Some(&second), 2, "lacks root 3"),
        (None, 2, "roots.json is missing"),
        (None, 0, "root.2.pk8 exists"),
    ] {
        for path in [&outer, &inner] {
            match record {
                Some(bytes) => fs::write(path, bytes).unwrap(),
                None if path.exists() => fs::remove_file(path).unwrap(),
                None => {}
            }
        }
        let error = why(stream.try_renew(build, Change::default(), NOW + 60));
        assert!(error.contains(reason), "{reason}: {error}");
    }
    let mut other = Stream::new(true);
    other.renew(Change::default(), NOW + 60);
    fs::write(&outer, &third).unwrap();
    other.hand_over(&other.record());
    fs::copy(other.dir().join(RECORD), &inner).unwrap();
    assert!(why(stream.try_renew(0, Change::default(), NOW)).contains("name different roots"));
    fs::remove_file(&inner).unwrap();
    fs::remove_file(stream.dir().join("delivery.json")).unwrap();
    assert!(why(stream.try_renew(0, Change::default(), NOW - DAY)).contains("clock"));
}

#[test]
fn keys_without_a_record_renew_their_first_root() {
    let mut stream = Stream::new(false);
    fs::remove_file(stream.dir().join(RECORD)).unwrap();
    // The release folder moved to the signing machine.
    fs::rename(
        stream.dir().join("release"),
        stream.temp.path().join("signer"),
    )
    .unwrap();
    let renewal = stream.renew(change("release"), NOW + 60);
    let names = |path: &PathBuf| path.file_name().unwrap().to_str().unwrap().to_owned();
    assert_eq!(
        renewal.release_files.iter().map(names).collect::<Vec<_>>(),
        ["roots.json", "targets.2.pk8", "timestamp.2.pk8"]
    );
    let signer = stream.temp.path().join("signer");
    for file in &renewal.release_files {
        fs::copy(stream.dir().join(file), signer.join(names(file))).unwrap();
    }
    let build = &stream.builds[0];
    let signed = sign_manifest(&signer, build, MANIFEST.into(), None, "r", NOW + 90, None).unwrap();
    assert_eq!(parse_root(signed.root.as_bytes()).unwrap().1.version, 2);
    let update = serde_json::from_slice(&signed.update).unwrap();
    assert_eq!(stream.install(0).take(&update, NOW + 90), Ok(2 << 40));
}

#[test]
fn a_release_leads_back_as_many_roots_as_the_host_follows() {
    let mut stream = Stream::new(true);
    let mut oldest = vec![];
    for n in 1..=17 {
        oldest.push(stream.renew(Change::default(), NOW + n).oldest);
    }
    assert_eq!(oldest[14..], [None, None, Some(2)]);
    let now = NOW + 60;
    assert!(why(stream.sign(0, now)).contains("Ship a new binary"));
    let update = stream.sign(1, now).unwrap();
    assert_eq!(update.root_chain.len(), MAX_ROOT_STEPS);
    for build in [1, 2, 17] {
        assert_eq!(stream.install(build).take(&update, now), Ok(1));
    }
}

#[test]
fn a_root_with_less_than_30_days_left_is_named() {
    let stream = Stream::new(true);
    let (_, root) = DeliveryBootstrap::parse_for_launch(&stream.builds[0]).unwrap();
    let at = |left: u64| notice(&root, root.expires_at - left, "delivery.json");
    assert_eq!(at(30 * DAY), None);
    for (left, text) in [
        (30 * DAY - 1, "Root 1 runs out in 29 days"),
        (DAY, "in 1 day."),
        (1, "in less than a day"),
        (0, "has run out"),
    ] {
        let notice = at(left).unwrap();
        assert!(
            notice.contains(text) && notice.contains("exact keys renew"),
            "{notice}"
        );
    }
}

/// The delivery.json of the newest root, changed as `edit` says.
fn edited(stream: &Stream, edit: impl FnOnce(&mut DeliveryBootstrap)) -> Vec<u8> {
    let bytes = stream.builds.last().unwrap();
    let (mut app, _) = DeliveryBootstrap::parse_for_launch(bytes).unwrap();
    edit(&mut app);
    serde_json::to_vec(&app).unwrap()
}

#[test]
fn the_file_of_a_built_app_renews_to_one_that_builds_again() {
    let built = |target: &str, names: &[&str]| {
        let mut stream = Stream::new(true);
        let file = edited(&stream, |app| {
            app.target = target.into();
            app.grants.insert("camera".into());
            app.linked_capabilities = names.iter().map(|name| name.to_string()).collect();
            app.embedded_bundle_id = Some("id".into());
        });
        stream.builds.push(file);
        let renewed = stream.try_renew(1, Change::default(), NOW + 60);
        stream.keep();
        let (app, _) = DeliveryBootstrap::parse_for_launch(&stream.builds[2]).unwrap();
        (renewed, app)
    };
    for (target, host, id) in [
        ("ios-arm64", "host.ios.v1.vectors", Some("id")),
        ("macos-arm64", "host.macos.v1", Some("id")),
        // Only an Android build writes the identity, and it writes a new one each time.
        ("android-arm64", "host.android.v1", None),
    ] {
        let (renewed, app) = built(target, &["scanner", host, "exact.module.v1.ab"]);
        assert_eq!(renewed.unwrap().version, 2);
        assert_eq!(Vec::from_iter(&app.linked_capabilities), ["scanner"]);
        assert_eq!(Vec::from_iter(&app.grants), ["camera"]);
        assert_eq!(app.embedded_bundle_id.as_deref(), id);
    }
    let (refused, app) = built("linux-x86_64/plain", &[]);
    let error = why(refused);
    assert!(error.contains("Use the one in the app's source"), "{error}");
    assert_eq!(app.root_version, 1, "a refusal writes nothing");
}

#[test]
fn only_the_key_files_of_a_role_are_read() {
    let mut stream = Stream::new(true);
    let release = stream.dir().join("release");
    for name in ["old", "1.bak", "+1", "01", ""] {
        fs::write(release.join(format!("targets.{name}.pk8")), "not a key").unwrap();
        fs::create_dir(stream.dir().join(format!("root.{name}.pk8"))).unwrap();
    }
    fs::create_dir(release.join("targets.7.pk8")).unwrap();
    // A damaged key that no root names any more does no harm.
    fs::write(release.join("targets.1.pk8"), "not a key").unwrap();
    stream.sign(0, NOW).unwrap();
    stream.renew(Change::default(), NOW + 60);
    fs::write(release.join("targets.pk8"), "not a key").unwrap();
    let error = why(stream.sign(0, NOW + 60));
    assert!(
        error.contains("lacks a targets key") && error.contains("targets.pk8 cannot be used"),
        "{error}"
    );
}

/// Replaces both records with one just under the size limit, its roots `apart` seconds apart.
fn crowd(stream: &mut Stream, apart: u64) -> (Vec<String>, u64) {
    let dir = stream.dir();
    let key = decode_key(&fs::read(dir.join("root.pk8")).unwrap()).unwrap();
    let signers = [key];
    let mut roots = Roots::read(&dir).unwrap().unwrap();
    let size = |roots: &Roots| roots.bytes().unwrap().len();
    let one = size(&roots) + 16;
    while size(&roots) + one <= METADATA_JSON_LIMIT {
        let mut next = roots.newest().clone();
        next.version += 1;
        next.issued_at += apart;
        next.expires_at += apart;
        roots
            .0
            .push(envelope(&signers, &serialize_root(&next)))
            .unwrap();
    }
    roots.write(&dir).unwrap();
    roots.write(&dir.join("release")).unwrap();
    let (text, newest) = roots.0.newest().clone();
    let file = edited(stream, |app| {
        app.root_version = newest.version;
        app.root_text = text;
    });
    stream.builds.push(file);
    (stream.record(), newest.issued_at)
}

#[test]
fn a_full_record_forgets_only_roots_that_no_app_can_follow_from() {
    let mut stream = Stream::new(true);
    let (before, last) = crowd(&mut stream, DAY);
    let count = before.len() as u64;
    // New release keys make the next roots no longer, so the limit is met again and again.
    let renewal = stream.renew(Change::default(), last + 60);
    assert_eq!(renewal.version, count + 1);
    let forgotten = renewal.forgotten.unwrap() as usize;
    let after = stream.record();
    assert_eq!(after[..after.len() - 1], before[forgotten..]);
    let size = fs::read(stream.dir().join(RECORD)).unwrap().len();
    assert!(size <= METADATA_JSON_LIMIT);

    // An older copy on the signing machine still agrees, and both can be read again.
    stream.hand_over(&before);
    stream.renew(Change::default(), last + 120);
    let update = stream.sign(1, last + 180).unwrap();
    assert_eq!(stream.install(1).take(&update, last + 180), Ok(1));
    let error = why(stream.sign(0, last + 180));
    assert!(error.contains("Ship a new binary"), "{error}");
}

#[test]
fn a_full_record_keeps_roots_that_have_not_run_out() {
    let mut stream = Stream::new(true);
    let (before, last) = crowd(&mut stream, 1);
    let change = change("root release");
    let error = why(stream.try_renew(1, change, last + 60));
    assert!(
        error.contains("root 1, the oldest in it, has not run out"),
        "{error}"
    );
    assert_eq!(stream.record(), before);
    let made = format!("root.{}.pk8", before.len() + 1);
    assert!(!stream.dir().join(made).exists());
}

/// Signs `root` with the keys that a thief copied from `dir`.
fn forge(dir: &Path, root: &RootMetadata) -> String {
    let key = decode_key(&fs::read(dir.join("root.pk8")).unwrap()).unwrap();
    envelope(&[key], &serialize_root(root))
}

#[test]
fn a_stolen_old_root_key_has_no_hold_on_an_app_past_the_renewal() {
    let mut stream = Stream::new(true);
    stream.renew(change("root"), NOW + 60);
    let now = NOW + 120;
    let good = stream.sign(0, now).unwrap();
    let mut app = stream.install(0);
    app.take(&good, now).unwrap();
    let parsed = |build: usize| {
        DeliveryBootstrap::parse_for_launch(&stream.builds[build])
            .unwrap()
            .1
    };
    // Another root 2, and a root 3, both signed with the key that root 1 names.
    let second = forge(&stream.dir(), &{
        let mut root = parsed(0);
        root.version = 2;
        root
    });
    let third = forge(&stream.dir(), &{
        let mut root = parsed(0);
        root.version = 3;
        root
    });
    let mut update = stream.sign(0, now).unwrap();
    update.root_chain = vec![second.clone(), third.clone()];
    assert!(app.take(&update, now).unwrap_err().contains("VersionJump"));
    update.root_chain = vec![good.root_chain[0].clone(), third];
    let refusal = app.take(&update, now).unwrap_err();
    assert!(refusal.contains("InsufficientSignatures"), "{refusal}");
    // An app that has not taken the renewal still trusts that key. Nothing else tells it better.
    update.root_chain = vec![second];
    assert_eq!(stream.install(0).take(&update, now), Ok(2));
    // The thief cannot continue the operator's record either.
    fs::remove_file(stream.dir().join("root.2.pk8")).unwrap();
    let error = why(stream.try_renew(1, Change::default(), now));
    assert!(error.contains("lacks a root key"), "{error}");
}

/// What a thief signs with the release key that `stream` has now.
fn thief(stream: &Stream, genuine: &SignedUpdateMetadata) -> impl Fn(u64) -> SignedUpdateMetadata {
    let key = fs::read(stream.dir().join("release/targets.pk8")).unwrap();
    let genuine = genuine.clone();
    move |sequence| {
        let (_, mut targets) = parse_targets(genuine.targets.as_bytes()).unwrap();
        targets.sequence = sequence;
        let mut update = genuine.clone();
        update.targets = envelope(&[decode_key(&key).unwrap()], &serialize_targets(&targets));
        update
    }
}

#[test]
fn a_stolen_release_key_leaves_numbers_for_the_root_after_it() {
    let mut stream = Stream::new(true);
    let genuine = stream.sign(0, NOW + 60).unwrap();
    let forge = thief(&stream, &genuine);
    let (now, top) = (NOW + 120, (2 << 40) - 1);
    let mut app = stream.install(0);
    for refused in [top + 1, u64::MAX] {
        let refusal = app.take(&forge(refused), now).unwrap_err();
        assert!(refusal.contains("SequenceRange"), "{refusal}");
    }
    // Until the renewal reaches it, the app trusts the key.
    assert_eq!(app.take(&forge(top), now), Ok(top));
    let renewal = stream.renew(change("release"), NOW + 60);
    assert_eq!(renewal.above_old_keys, Some((top + 1, true)));
    for closed in [2, top, 3 << 40] {
        let refusal = why(stream.sign_as(0, Some(closed), now));
        assert!(
            refusal.contains("Root 2 now opens 2199023255552 to 3298534883327"),
            "{refusal}"
        );
    }
    let recovery = stream.sign(0, now).unwrap();
    assert_eq!(app.take(&recovery, now), Ok(top + 1));
    assert_eq!(stream.install(0).take(&recovery, now), Ok(top + 1));
    for chain in [&[][..], &recovery.root_chain] {
        let mut update = forge(top);
        update.root_chain = chain.to_vec();
        let refusal = app.take(&update, now).unwrap_err();
        assert!(refusal.contains("InsufficientSignatures"), "{refusal}");
    }
    // A renewal that keeps the keys goes on with the numbers.
    assert_eq!(stream.renew(change("root"), now).above_old_keys, None);
    assert_eq!(sequence(&stream.sign(0, now).unwrap()), top + 2);
}

#[test]
fn a_renewal_names_the_next_number_only_beside_the_last_one() {
    for absent in [false, true] {
        let mut stream = Stream::new(true);
        let release = stream.dir().join("release");
        if absent {
            fs::remove_file(release.join("sequence")).unwrap();
        }
        let renewal = stream.renew(change("release"), NOW);
        assert_eq!(renewal.above_old_keys, None, "absent: {absent}");
    }
}

#[test]
fn a_release_is_compared_with_the_published_one_to_see_if_it_starts_a_range() {
    let mut stream = Stream::new(true);
    stream.sign(0, NOW).unwrap();
    stream.renew(change("release"), NOW);
    let (release, held) = (stream.dir().join("release"), stream.record()[0].clone());
    // The second follows a first that was signed and never published.
    for _ in 0..2 {
        let before = Some((1, held.as_str()));
        let build = &stream.builds[0];
        let signed = sign_manifest(&release, build, MANIFEST.into(), None, "r", NOW, before);
        assert!(signed.unwrap().new_range);
    }
}

#[test]
fn a_published_sequence_that_no_root_opens_leaves_the_range_warning() {
    let mut stream = Stream::new(true);
    stream.sign(0, NOW).unwrap();
    stream.renew(change("release"), NOW);
    let (release, held) = (stream.dir().join("release"), stream.record()[0].clone());
    let before = Some((0, held.as_str()));
    let build = &stream.builds[0];
    let signed = sign_manifest(&release, build, MANIFEST.into(), None, "r", NOW, before).unwrap();
    assert_eq!((signed.sequence, signed.new_range), (2 << 40, true));
}

#[test]
fn no_sequence_is_signed_above_the_last_that_every_host_holds() {
    let mut stream = Stream::new(true);
    let (_, mut root) = DeliveryBootstrap::parse_for_launch(&stream.builds[0]).unwrap();
    root.version = 8191;
    let text = forge(&stream.dir(), &root);
    let release = stream.dir().join("release");
    for folder in [&stream.dir(), &release] {
        fs::write(folder.join(RECORD), serde_json::to_vec(&[&text]).unwrap()).unwrap();
    }
    let build = edited(&stream, |app| {
        app.root_version = 8191;
        app.root_text = text;
    });
    stream.builds.push(build);
    let last = (1 << 53) - 1;
    fs::write(release.join("sequence"), (last - 2).to_string()).unwrap();
    let refusal = why(stream.sign_as(1, Some(last + 1), NOW));
    assert!(
        refusal.contains("Root 8191 now opens 9007199254740990 to 9007199254740991"),
        "{refusal}"
    );
    assert_eq!(sequence(&stream.sign_as(1, Some(last), NOW).unwrap()), last);
    let ends = "the range of root 8191 ends at sequence 9007199254740991 at the latest";
    let refusal = why(stream.sign(1, NOW));
    assert!(refusal.contains(ends), "{refusal}");
    // A later root opens none either, and no floor in a new binary helps.
    let renewal = stream.try_renew(1, change("release"), NOW).unwrap();
    assert_eq!(renewal.above_old_keys, None);
    stream.keep();
    let refusal = why(stream.sign(2, NOW));
    assert!(
        refusal.contains("the range of root 8192 ends at sequence 9007199254740991"),
        "{refusal}"
    );
    // So does a stream that was above it before the limit.
    let old = Stream::new(true);
    let release = old.dir().join("release");
    fs::write(release.join("sequence"), (1u64 << 60).to_string()).unwrap();
    let refusal = why(old.sign(0, NOW));
    assert!(
        refusal.contains("`channel` or `domain` of its own"),
        "{refusal}"
    );
}

#[test]
fn an_app_goes_from_the_first_root_to_the_fifth_past_a_thief() {
    let mut stream = Stream::new(true);
    let forge = thief(&stream, &stream.sign(0, NOW).unwrap());
    let mut app = stream.install(0);
    app.take(&forge((2 << 40) - 1), NOW).unwrap();
    for text in ["release", "", "release", "root"] {
        stream.renew(change(text), NOW + 60);
    }
    let update = stream.sign(0, NOW + 120).unwrap();
    assert_eq!(app.take(&update, NOW + 120), Ok(4 << 40));
}

#[test]
fn a_stream_above_its_range_goes_on_when_the_binary_names_its_numbers() {
    let stream = Stream::new(true);
    let (release, now) = (stream.dir().join("release"), NOW + 60);
    let date = 20_270_101_120_000;
    fs::write(release.join("sequence"), date.to_string()).unwrap();
    let refusal = why(stream.sign(0, now));
    assert!(
        refusal.contains("\"targets_seq_floor\": 20270101120000"),
        "{refusal}"
    );
    let mut stream = stream;
    let file = edited(&stream, |app| app.targets_seq_floor = date);
    stream.builds.push(file);
    let update = stream.sign(1, now).unwrap();
    assert_eq!(stream.install(1).take(&update, now), Ok(date + 1));
    assert!(stream.install(0).take(&update, now).is_err());
    // Root 2 opens nothing above what the old keys could sign. A binary with the next floor does.
    let next = stream.renew(change("release"), now).above_old_keys;
    assert_eq!(next, Some((19 << 40, false)));
    let file = edited(&stream, |app| app.targets_seq_floor = 19 << 40);
    stream.builds.push(file);
    let update = stream.sign(3, now).unwrap();
    assert_eq!(stream.install(3).take(&update, now), Ok((19 << 40) + 1));
}

#[test]
fn a_mirror_cannot_take_an_app_back() {
    let mut stream = Stream::new(true);
    let first = stream.sign(0, NOW).unwrap();
    stream.renew(Change::default(), NOW + 60);
    let second = stream.sign(0, NOW + 60).unwrap();
    stream.renew(Change::default(), NOW + 60);
    let now = NOW + 120;
    let third = stream.sign(0, now).unwrap();
    let mut app = stream.install(0);
    app.take(&third, now).unwrap();
    // The keys are the same, so the sequence refuses the first and the chain the second.
    assert!(app.take(&first, now).unwrap_err().contains("Rollback"));
    assert!(app.take(&second, now).unwrap_err().contains("VersionJump"));
    assert_eq!(
        app.take(&third, now),
        Ok(3),
        "the app still takes its release"
    );
}

#[test]
fn of_two_renewals_from_one_root_an_app_follows_the_one_it_took() {
    let mut stream = Stream::new(true);
    let aside = stream.temp.path().join("other");
    let release = aside.join("release");
    fs::create_dir_all(&release).unwrap();
    for name in ["root.pk8", RECORD, "delivery.json", "release/targets.pk8"] {
        fs::copy(stream.dir().join(name), aside.join(name)).unwrap();
    }
    fs::write(release.join("sequence"), "1").unwrap();
    let first = aside.join("first.json");
    fs::write(&first, &stream.builds[0]).unwrap();
    stream.renew(Change::default(), NOW + 60);
    renew(&aside, &first, Change::default(), NOW + 61).unwrap();
    let now = NOW + 120;
    let here = stream.sign(0, now).unwrap();
    let mut app = stream.install(0);
    app.take(&here, now).unwrap();
    let there = sign_manifest(
        &aside.join("release"),
        &stream.builds[0],
        MANIFEST.into(),
        None,
        "r",
        now,
        None,
    );
    let there: SignedUpdateMetadata = serde_json::from_slice(&there.unwrap().update).unwrap();
    assert!(app.take(&there, now).unwrap_err().contains("VersionJump"));
    assert_eq!(stream.install(0).take(&there, now), Ok(2));
    // The app goes on with the stream it took.
    let next = stream.sign(0, now).unwrap();
    assert_eq!(app.take(&next, now), Ok(2));

    // The command sees the fork as soon as the two records meet.
    fs::copy(
        aside.join(RECORD),
        stream.dir().join("release").join(RECORD),
    )
    .unwrap();
    let error = why(stream.try_renew(1, Change::default(), now));
    assert!(error.contains("name different roots"), "{error}");
    let error = why(stream.sign(1, now));
    assert!(error.contains("lacks root 2"), "{error}");
}

#[test]
fn a_mac_check_counts_a_later_root_only_when_it_follows_the_shipped_one() {
    let mut stream = Stream::new(true);
    stream.renew(Change::default(), NOW + 60);
    stream.renew(Change::default(), NOW + 60);
    let mut other = Stream::new(true);
    other.renew(Change::default(), NOW + 60);
    let app = |stream: &Stream, build: usize| {
        DeliveryBootstrap::parse_for_launch(&stream.builds[build])
            .unwrap()
            .0
    };
    let shipped = app(&stream, 0);
    let release = stream.dir().join("release");
    let ends = |keys: Option<&Path>, build: usize| {
        Roots::between(keys, &shipped, &app(&stream, build)).map(|roots| roots.newest().version)
    };
    // The next root proves itself. One further on needs the list.
    assert_eq!(ends(None, 0).unwrap(), 1);
    assert_eq!(ends(None, 1).unwrap(), 2);
    assert!(why(ends(None, 2)).contains("Name the folder with roots.json"));
    assert_eq!(ends(Some(&release), 2).unwrap(), 3);
    for keys in [None, Some(&*release)] {
        why(Roots::between(keys, &shipped, &app(&other, 1)));
    }
    fs::remove_file(release.join(RECORD)).unwrap();
    assert!(why(ends(Some(&release), 1)).contains("roots.json is missing"));
}

#[test]
fn a_restored_backup_refuses_when_any_later_key_file_exists() {
    let mut stream = Stream::new(true);
    let dir = stream.dir();
    let first = fs::read(dir.join(RECORD)).unwrap();
    stream.renew(Change::default(), NOW + 60);
    stream.renew(change("root release"), NOW + 60);
    // Only the lists and delivery.json come back from the backup.
    for folder in [&dir, &dir.join("release")] {
        fs::write(folder.join(RECORD), &first).unwrap();
    }
    fs::write(dir.join("delivery.json"), &stream.builds[0]).unwrap();
    // One of the two key files can be on another machine.
    let aside = stream.temp.path().join("aside");
    for (kept, other) in [
        ("root.3.pk8", "release/targets.3.pk8"),
        ("release/targets.3.pk8", "root.3.pk8"),
    ] {
        fs::rename(dir.join(other), &aside).unwrap();
        let error = why(stream.try_renew(0, Change::default(), NOW + 120));
        let name = kept.trim_start_matches("release/");
        assert!(error.contains(&format!("{name} exists")), "{error}");
        assert!(!error.contains("move the key file away"), "{error}");
        assert_eq!(fs::read(dir.join(RECORD)).unwrap(), first);
        fs::rename(&aside, dir.join(other)).unwrap();
    }
}

#[test]
fn a_later_key_file_without_a_record_is_refused() {
    for name in ["targets.2.pk8", "timestamp.3.pk8"] {
        let mut stream = Stream::new(false);
        let release = stream.dir().join("release");
        stream.renew(Change::default(), NOW + 60);
        for folder in [&stream.dir(), &release] {
            fs::remove_file(folder.join(RECORD)).unwrap();
        }
        fs::copy(release.join("targets.pk8"), release.join(name)).unwrap();
        for error in [
            why(stream.sign(0, NOW + 60)),
            why(stream.try_renew(0, Change::default(), NOW + 60)),
        ] {
            assert!(
                error.contains(&format!("{name} exists"))
                    && error.contains("Copy the newest roots.json"),
                "{error}"
            );
        }
        assert_eq!(fs::read_to_string(release.join("sequence")).unwrap(), "0");
    }
}

#[test]
fn a_renewal_refuses_another_root_of_the_newest_version() {
    let mut stream = Stream::new(true);
    let dir = stream.dir();
    let first = fs::read(dir.join(RECORD)).unwrap();
    stream.renew(Change::default(), NOW + 60);
    let published = stream.builds[1].clone();
    // A second root 2, made from a backup.
    for folder in [&dir, &dir.join("release")] {
        fs::write(folder.join(RECORD), &first).unwrap();
    }
    fs::remove_file(dir.join("delivery.json")).unwrap();
    stream.try_renew(0, Change::default(), NOW + 61).unwrap();
    stream.keep();
    let fork = fs::read(dir.join(RECORD)).unwrap();
    fs::write(dir.join("delivery.json"), &published).unwrap();
    let error = why(stream.try_renew(2, Change::default(), NOW + 120));
    assert!(
        error.contains("has root 2, which roots.json does not list"),
        "{error}"
    );
    assert_eq!(fs::read(dir.join("delivery.json")).unwrap(), published);
    assert_eq!(fs::read(dir.join(RECORD)).unwrap(), fork);
    // An older file of the same list is out of date and no fork.
    fs::write(dir.join("delivery.json"), &stream.builds[0]).unwrap();
    stream.try_renew(2, Change::default(), NOW + 120).unwrap();
}

#[test]
fn no_root_follows_the_highest_version() {
    let mut stream = Stream::new(true);
    let dir = stream.dir();
    let (_, mut root) = DeliveryBootstrap::parse_for_launch(&stream.builds[0]).unwrap();
    root.version = u64::MAX;
    let text = forge(&dir, &root);
    let record = serde_json::to_vec(&[&text]).unwrap();
    for folder in [&dir, &dir.join("release")] {
        fs::write(folder.join(RECORD), &record).unwrap();
    }
    let build = edited(&stream, |app| {
        app.root_version = u64::MAX;
        app.root_text = text;
    });
    stream.builds.push(build);
    let error = why(stream.try_renew(1, Change::default(), NOW + 60));
    assert!(error.contains("highest version"), "{error}");
    // It still signs.
    let release = stream.dir().join("release");
    fs::write(release.join("sequence"), (1u64 << 52).to_string()).unwrap();
    assert_eq!(sequence(&stream.sign(1, NOW + 60).unwrap()), (1 << 52) + 1);
    assert_eq!(fs::read(dir.join(RECORD)).unwrap(), record);
}

#[test]
fn a_record_that_cannot_shrink_says_which_rule_holds_its_oldest_root() {
    let mut stream = Stream::new(true);
    for n in 1..=16 {
        stream.renew(Change::default(), NOW + n);
    }
    let mut roots = Roots::read(&stream.dir()).unwrap().unwrap();
    let limit = roots.bytes().unwrap().len() - 1;
    let end = NOW + 200 * DAY;
    // Seventeen roots: a release still leads on from the first, whether or not it has run out.
    for now in [NOW, end] {
        let error = why(roots.fit(limit, now));
        assert!(
            error.contains("releases still lead on from root 1") && error.contains("new binary"),
            "{error}"
        );
    }
    stream.renew(Change::default(), NOW + 17);
    roots = Roots::read(&stream.dir()).unwrap().unwrap();
    let error = why(roots.fit(limit, NOW + 18));
    assert!(error.contains("has not run out. Renew again"), "{error}");
    let limit = roots.bytes().unwrap().len() - 1;
    assert_eq!(roots.fit(limit, end).unwrap(), Some(1));
}

#[test]
fn a_release_reaches_the_root_before_it_under_the_list_it_is_signed_with() {
    let mut stream = Stream::new(true);
    for n in 1..=17 {
        stream.renew(Change::default(), NOW + n);
    }
    let release = stream.dir().join("release");
    let record = stream.record();
    let sign = |before: &str| {
        let build = &stream.builds[17];
        let now = NOW + 60;
        sign_manifest(
            &release,
            build,
            MANIFEST.into(),
            None,
            "r",
            now,
            Some((0, before)),
        )
    };
    // The list grew to 18 roots after the caller had read it with 17.
    assert!(why(sign(&record[0])).contains("Ship a new binary"));
    let mut other = Stream::new(true);
    other.renew(Change::default(), NOW + 60);
    assert!(why(sign(&other.record()[1])).contains("newest roots.json"));
    assert_eq!(fs::read_to_string(release.join("sequence")).unwrap(), "0");
    assert_eq!(sign(&record[1]).unwrap().root, record[17]);
}

#[test]
fn a_renewal_lists_the_release_keys_that_an_interrupted_one_left() {
    for signed_head in [false, true] {
        let mut stream = Stream::new(signed_head);
        let dir = stream.dir();
        let signer = stream.temp.path().join("signer");
        fs::create_dir(&signer).unwrap();
        for entry in fs::read_dir(dir.join("release")).unwrap() {
            let path = entry.unwrap().path();
            fs::copy(&path, signer.join(path.file_name().unwrap())).unwrap();
        }
        let given = stream.temp.path().join("given.json");
        fs::write(&given, &stream.builds[0]).unwrap();
        let interrupted = renew_with(&dir, &given, change("release"), NOW + 60, |path, _| {
            let full = std::io::Error::from(std::io::ErrorKind::StorageFull);
            Err(unwritten(path)(full).into())
        });
        assert!(why(interrupted).contains("cannot write delivery.json"));
        assert_eq!(stream.record().len(), 2);

        let renewal = stream.renew(Change::default(), NOW + 120);
        let mut files = vec!["release/roots.json", "release/targets.2.pk8"];
        if !signed_head {
            files.push("release/timestamp.2.pk8");
        }
        assert_eq!(
            renewal.release_files,
            files.iter().map(PathBuf::from).collect::<Vec<_>>()
        );
        // Those files are all that the signing machine lacks.
        for file in &renewal.release_files {
            fs::copy(dir.join(file), signer.join(file.file_name().unwrap())).unwrap();
        }
        let (build, now) = (&stream.builds[0], NOW + 180);
        let signed = sign_manifest(&signer, build, MANIFEST.into(), None, "r", now, None).unwrap();
        let update = serde_json::from_slice(&signed.update).unwrap();
        assert_eq!(stream.install(0).take(&update, now), Ok(2 << 40));

        // A key that the newest root no longer names is not copied again.
        let renewal = stream.renew(change("release"), NOW + 240);
        let files: Vec<_> = files
            .iter()
            .map(|name| name.replace(".2.", ".4."))
            .collect();
        assert_eq!(
            renewal.release_files,
            files.iter().map(PathBuf::from).collect::<Vec<_>>()
        );
    }
}

#[cfg(unix)]
#[test]
fn a_check_reads_only_the_list_in_the_keys_folder() {
    use std::os::unix::fs::PermissionsExt;
    let mut stream = Stream::new(true);
    stream.renew(change("release"), NOW + 60);
    stream.renew(Change::default(), NOW + 60);
    let app = |build: usize| {
        DeliveryBootstrap::parse_for_launch(&stream.builds[build])
            .unwrap()
            .0
    };
    let release = stream.dir().join("release");
    let mode = |mode| fs::set_permissions(&release, fs::Permissions::from_mode(mode)).unwrap();
    // The list can be opened, and the names of the other files cannot be read.
    mode(0o300);
    let roots = Roots::between(Some(&release), &app(0), &app(2));
    mode(0o700);
    assert_eq!(roots.unwrap().newest().version, 3);
}

#[test]
fn renewal_holds_the_signers_lock_until_the_files_are_ready() {
    let stream = Stream::new(true);
    let dir = stream.dir();
    let release = dir.join("release");
    drop(lock(&release).unwrap());
    let probe = fs::OpenOptions::new()
        .write(true)
        .open(release.join("lock"))
        .unwrap();
    renew_with(
        &dir,
        &dir.join("delivery.json"),
        change("release"),
        NOW + 1,
        |path, bytes| {
            assert!(matches!(
                probe.try_lock(),
                Err(std::fs::TryLockError::WouldBlock)
            ));
            replace(path, bytes)
        },
    )
    .unwrap();
    probe.try_lock().unwrap();
}

#[test]
fn renewal_checks_the_stream_even_when_the_first_root_is_forgotten() {
    let mut stream = Stream::new(true);
    for n in 1..=17 {
        stream.renew(Change::default(), NOW + n);
    }
    let dir = stream.dir();
    let mut roots = Roots::read(&dir).unwrap().unwrap();
    let now = NOW + 100 * DAY;
    assert_eq!(
        roots.fit(roots.bytes().unwrap().len() - 1, now).unwrap(),
        Some(1)
    );
    roots.write(&dir).unwrap();
    roots.write(&dir.join("release")).unwrap();
    let output = dir.join("delivery.json");
    for (field, replacement) in [
        ("example.app", "other"),
        ("stable", "other"),
        ("ios-arm64", "macos-arm64"),
    ] {
        let other = stream.temp.path().join(field);
        let config = stream.temp.path().join("config.json");
        fs::write(&config, CONFIG.replace(field, replacement)).unwrap();
        keys(&other, &config, NOW, true).unwrap();
        let foreign = fs::read(other.join("delivery.json")).unwrap();
        fs::write(&output, &foreign).unwrap();
        let error = why(stream.try_renew(17, Change::default(), now));
        assert!(
            error.contains("different domain, channel or target"),
            "{error}"
        );
        assert_eq!(fs::read(&output).unwrap(), foreign);
    }
    fs::write(&output, &stream.builds[0]).unwrap();
    stream.try_renew(17, Change::default(), now).unwrap();
}
