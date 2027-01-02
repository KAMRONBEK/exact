//! Offline reference signer for app delivery (LLP 1172.014 E5).
use exact_delivery::{host::SignedUpdateMetadata, verify_head, DeliveryBootstrap, Schema};
use exact_delivery::{BundleManifest, FEATURE_HOSTS};
use exact_trust::*;
use ring::signature::{Ed25519KeyPair, KeyPair};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;

#[path = "signing_roots.rs"]
pub(crate) mod roots;
use roots::Roots;

pub(crate) type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

/// A failed write, named without its folder, which can be the one with the keys.
fn unwritten<'a>(path: &'a Path) -> impl Fn(std::io::Error) -> String + 'a {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    move |e| format!("cannot write {name}: {}", e.kind())
}

fn temporary(path: &Path, bytes: &[u8]) -> Result<tempfile::NamedTempFile> {
    let write = || {
        let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
        file.write_all(bytes)?;
        file.as_file().sync_all()?;
        Ok(file)
    };
    Ok(write().map_err(unwritten(path))?)
}

fn save(path: &Path, bytes: &[u8]) -> Result<()> {
    let kept = temporary(path, bytes)?.persist_noclobber(path);
    kept.map_err(|e| unwritten(path)(e.error))?;
    Ok(())
}

/// Writes a whole file in place of the one before it.
fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    let kept = temporary(path, bytes)?.persist(path);
    kept.map_err(|e| unwritten(path)(e.error))?;
    Ok(())
}

fn private_dir(path: &Path) -> Result<()> {
    let mut directory = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut directory, 0o700);
    Ok(directory.create(path)?)
}

/// Keeps a second signer out of `dir` until the file is dropped. Its keys can change, so the
/// lock has a file of its own.
fn lock(dir: &Path) -> Result<fs::File> {
    let mut options = fs::OpenOptions::new();
    let file = options
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("lock"))
        .map_err(|e| format!("lock in the keys folder: {e}"))?;
    file.lock()?;
    Ok(file)
}

fn generate() -> Result<(ring::pkcs8::Document, Ed25519KeyPair)> {
    let bytes = Ed25519KeyPair::generate_pkcs8(&ring::rand::SystemRandom::new())
        .map_err(|_| "key generation failed")?;
    let pair = decode_key(bytes.as_ref())?;
    Ok((bytes, pair))
}

fn decode_key(bytes: &[u8]) -> Result<Ed25519KeyPair> {
    Ed25519KeyPair::from_pkcs8(bytes).map_err(|_| "invalid Ed25519 PKCS#8 key".into())
}

fn public(key: &Ed25519KeyPair) -> PublicKeyEntry {
    let public_key = key.public_key().as_ref().try_into().unwrap();
    PublicKeyEntry {
        key_id: key_id(&public_key),
        public_key,
    }
}

fn single(key: &Ed25519KeyPair) -> RoleKeys {
    RoleKeys {
        threshold: 1,
        keys: vec![public(key)],
    }
}

fn envelope(keys: &[Ed25519KeyPair], payload: &str) -> String {
    let sign = |key: &Ed25519KeyPair| SignatureEntry {
        key_id: public(key).key_id,
        signature: key.sign(payload.as_bytes()).as_ref().try_into().unwrap(),
    };
    encode_envelope(payload, &keys.iter().map(sign).collect::<Vec<_>>())
}

/// A static origin has no signer to run every day, so each release carries its own expiry.
fn set_signed_head(root: &mut RootMetadata) {
    root.freshness = FreshnessPolicy::SignedHead {
        max_age_secs: DEFAULT_SIGNED_HEAD_MAX_AGE,
    };
    root.max_targets_validity = DEFAULT_SIGNED_HEAD_MAX_AGE;
    root.timestamp = RoleKeys {
        threshold: 0,
        keys: vec![],
    };
}

pub(crate) fn keys(dir: &Path, config: &Path, now: u64, signed_head: bool) -> Result<()> {
    let mut config: serde_json::Value = serde_json::from_slice(&fs::read(config)?)?;
    if !config.is_object()
        || config.get("root_text").is_some()
        || config.get("root_version").is_some()
    {
        return Err("supply a fresh bootstrap without root_text or root_version".into());
    }
    config["root_text"] = "".into();
    config["root_version"] = 1.into();
    let mut app: DeliveryBootstrap = serde_json::from_value(config)?;
    let (root_key, key) = generate()?;
    let (targets_key, targets) = generate()?;
    let (timestamp_key, timestamp) = generate()?;
    let mut root = RootMetadata {
        domain: app.domain.clone(),
        channel: app.channel.clone(),
        version: 1,
        issued_at: now,
        expires_at: now + MAX_SIGNED_HEAD_AGE,
        freshness: FreshnessPolicy::Automated {
            max_age_secs: DEFAULT_AUTOMATED_MAX_AGE,
        },
        max_targets_validity: DEFAULT_AUTOMATED_MAX_AGE,
        root: single(&key),
        targets: single(&targets),
        timestamp: single(&timestamp),
    };
    if signed_head {
        set_signed_head(&mut root);
    }
    app.root_text = envelope(&[key], &serialize_root(&root));
    let bytes = serde_json::to_vec_pretty(&app)?;
    DeliveryBootstrap::parse_for_launch(&bytes)?;
    let roots = Roots::first(app.root_text.clone())?;
    roots::check_current(&roots, now)?;
    private_dir(dir)?;
    let release = dir.join("release");
    private_dir(&release)?;
    save(&dir.join("root.pk8"), root_key.as_ref())?;
    save(&release.join("targets.pk8"), targets_key.as_ref())?;
    if !signed_head {
        save(&release.join("timestamp.pk8"), timestamp_key.as_ref())?;
    }
    save(
        &release.join("sequence"),
        app.targets_seq_floor.to_string().as_bytes(),
    )?;
    roots.write(dir)?;
    roots.write(&release)?;
    save(&dir.join("delivery.json"), &bytes)
}

pub(crate) fn sign(
    dir: &Path,
    bootstrap: &Path,
    path: &Path,
    digest: &str,
    seq: Option<u64>,
    commit: &str,
    now: u64,
) -> Result<Signed> {
    let mut manifest = String::new();
    let limit = exact_delivery::host::METADATA_JSON_LIMIT;
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_string(&mut manifest)?;
    let mismatch = "manifest exceeds the metadata bound or differs from the approved digest";
    if manifest.len() > limit {
        return Err(mismatch.into());
    }
    let bootstrap = fs::read(bootstrap)?;
    if sha256_hex(manifest.as_bytes()) != digest {
        // A check for an older binary can omit unused picture readers.
        let (app, _) = DeliveryBootstrap::parse_for_launch(&bootstrap)?;
        let mut candidate: BundleManifest = serde_json::from_str(&manifest)?;
        if !exact_delivery::prepare::retain_picture_readers(
            &app,
            &mut candidate.linked_capabilities,
        ) {
            return Err(mismatch.into());
        }
        manifest = serde_json::to_string(&candidate)?;
        if manifest.len() > limit || sha256_hex(manifest.as_bytes()) != digest {
            return Err(mismatch.into());
        }
    }
    let signed = sign_manifest(dir, &bootstrap, manifest, seq, commit, now, None)?;
    save(&path.with_file_name("update.json"), &signed.update)?;
    Ok(signed)
}

#[allow(dead_code)] // The example signer reports nothing.
#[derive(Debug)]
pub(crate) struct Signed {
    pub update: Vec<u8>,
    /// The text of the newest root that the release names.
    pub root: String,
    pub sequence: u64,
    /// The release before this one is in an older range, so no app falls back to it.
    pub new_range: bool,
}

/// Signs for the binary that `bootstrap` belongs to, under the newest root of the record in
/// `dir`. `before` has the sequence and the newest root of the release that this one replaces,
/// and the release also carries the roots that lead on from there. The sequence is 0 if no app
/// can have taken that release. Without `seq`, it takes the first sequence that is open.
pub(crate) fn sign_manifest(
    dir: &Path,
    bootstrap: &[u8],
    manifest: String,
    seq: Option<u64>,
    commit: &str,
    now: u64,
    before: Option<(u64, &str)>,
) -> Result<Signed> {
    let (app, _) = DeliveryBootstrap::parse_for_launch(bootstrap)?;
    check_host_plan(&app, &manifest)?;
    // Another release can be signing. A process that starts meanwhile can also hold a copy
    // of a closed lock until it runs its own program.
    let _lock = lock(dir)?;
    let roots = Roots::of(dir, &app)?;
    roots::check_current(&roots, now)?;
    let root = roots.newest().clone();
    let (root_chain, steps) = roots.chain(&app)?;
    if let Some((_, held)) = before {
        roots.list().check_reaches(held)?;
    }
    let sequence = dir.join("sequence");
    let mut last = fs::read_to_string(&sequence)?.parse::<u64>()?;
    // The file can name a sequence that was never published.
    let published = before.map(|(sequence, _)| sequence);
    let replaced = published.filter(|sequence| *sequence > 0).unwrap_or(last);
    last = last.max(replaced);
    let open = roots.open(&app, last)?;
    let seq = seq.unwrap_or(open.start);
    if !open.contains(&seq) {
        return Err(format!("sequence {seq} is not open. Root {} now opens {} to {}. Leave --sequence out to take the first of them", root.version, open.start, open.end - 1).into());
    }
    let age = match root.freshness {
        FreshnessPolicy::Automated { max_age_secs }
        | FreshnessPolicy::SignedHead { max_age_secs } => max_age_secs,
    };
    let expires_at = (now + age.min(root.max_targets_validity)).min(root.expires_at);
    let targets = envelope(
        &roots::role_keys(dir, "targets", &root.targets)?,
        &serialize_targets(&TargetsMetadata {
            domain: app.domain.clone(),
            channel: app.channel.clone(),
            sequence: seq,
            issued_at: now,
            expires_at,
            target: app.target.clone(),
            commit: commit.into(),
            manifest_sha256: sha256_bytes(manifest.as_bytes()),
            manifest_bytes: manifest.len() as u64,
            core_sha256: None,
            qualification_sha256: None,
        }),
    );
    let timestamp = match root.freshness {
        FreshnessPolicy::SignedHead { .. } => None,
        FreshnessPolicy::Automated { .. } => Some(envelope(
            &roots::role_keys(dir, "timestamp", &root.timestamp)?,
            &serialize_timestamp(&TimestampMetadata {
                domain: app.domain.clone(),
                channel: app.channel.clone(),
                timestamp_seq: seq,
                issued_at: now,
                expires_at,
                targets_sequence: seq,
                targets_sha256: sha256_bytes(targets.as_bytes()),
            }),
        )),
    };
    let v = app.schema_version;
    let config = app.into_host_config(
        Default::default(),
        Default::default(),
        Schema {
            min_read: v,
            max_read: v,
            writes: v,
        },
        Default::default(),
    );
    let policy = VerifierPolicy::app(config.bootstrap.targets_seq_floor);
    let verified = verify_update(
        &config.bootstrap.into_trust_state(),
        Some(now),
        &steps,
        timestamp.as_deref().map(str::as_bytes),
        targets.as_bytes(),
        &RingEd25519Verifier,
        policy,
    )
    .map_err(|e| e.error)?;
    verify_head(&verified, manifest.as_bytes(), &config.envelope)?;
    let update = serde_json::to_vec(&SignedUpdateMetadata {
        root_chain,
        timestamp,
        targets,
        manifest,
    })?;
    if update.len() > exact_delivery::host::METADATA_JSON_LIMIT {
        return Err("signed metadata exceeds the host limit".into());
    }
    // Reserve the sequence before exposing its signature, even if publication fails.
    replace(&sequence, seq.to_string().as_bytes())?;
    Ok(Signed {
        update,
        root: roots.list().newest().0.clone(),
        sequence: seq,
        new_range: replaced > 0 && sequence_range(replaced) != sequence_range(seq),
    })
}

/// A build's host features describe the plan it built (LLP 1172.014 E2).
fn check_host_plan(app: &DeliveryBootstrap, manifest: &str) -> Result<()> {
    let mut hosts = FEATURE_HOSTS.iter();
    let Some(host) = hosts.find(|host| app.linked_capabilities.contains(host.name)) else {
        return Ok(());
    };
    let name = host.name;
    let asset = if name == exact_delivery::MAC_HOST {
        exact_delivery::mac_plan_name(&app.linked_capabilities)
    } else {
        host.asset
    };
    let manifest: BundleManifest = serde_json::from_str(manifest)?;
    if !manifest.linked_capabilities.contains(name) {
        return Err(format!(
            "copy linked_capabilities, with {name}, from the build of this {asset}"
        )
        .into());
    }
    let caps = manifest.linked_capabilities.iter();
    let named = caps.filter(|cap| cap.starts_with(host.plan));
    if !manifest.assets.contains_key(asset) || !named.eq(&host.plan_files(&manifest.assets)) {
        return Err(format!("the host features describe another {asset} or a file built with it; copy linked_capabilities and assets from the build of this {asset}").into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_delivery::host::HostSession;
    use exact_delivery::{encode_hex, PriorTermination};

    const CONFIG: &str = r#"{"domain":"example.app","channel":"stable","origin":"https://example.com","target":"ios-arm64","runtime_abi":1,"plan_format":7,"schema_version":1}"#;
    const MANIFEST: &str = r#"{"target":"ios-arm64","runtime_abi":1,"plan_format":7,"grants":[],"linked_capabilities":[],"schema":{"min_read":1,"max_read":1,"writes":1},"assets":{}}"#;

    #[test]
    fn a_static_release_expires_with_its_root() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join("private");
        let config = temp.path().join("input.json");
        fs::write(&config, CONFIG)?;
        keys(&dir, &config, 10000, true)?;
        let bootstrap = fs::read(dir.join("delivery.json"))?;
        let (_, root) = DeliveryBootstrap::parse_for_launch(&bootstrap)?;
        assert!(matches!(root.freshness, FreshnessPolicy::SignedHead { .. }));
        let bytes = sign_manifest(
            &dir.join("release"),
            &bootstrap,
            MANIFEST.into(),
            None,
            "release-1",
            root.expires_at - 3600,
            None,
        )?
        .update;
        let update: SignedUpdateMetadata = serde_json::from_slice(&bytes)?;
        let (_, targets) = parse_targets(update.targets.as_bytes())?;
        assert_eq!(targets.expires_at, root.expires_at);
        let mut host = HostSession::launch_bootstrap_assets_json(
            &bootstrap,
            temp.path().join("store"),
            temp.path().to_owned(),
            b"{}",
            PriorTermination::Unknown,
        )?;
        assert!(host.stage_metadata_json(&bytes, root.expires_at).is_err());
        host.stage_metadata_json(&bytes, root.expires_at - 1)?;
        Ok(())
    }

    #[test]
    fn a_signed_head_stages_in_the_host_and_rejects_mismatched_inputs() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let dir = temp.path().join("private");
        let config = temp.path().join("input.json");
        fs::write(&config, CONFIG)?;
        let now = 10000;
        let invalid = temp.path().join("invalid.json");
        fs::write(
            &invalid,
            fs::read_to_string(&config)?.replace("https:", "http:"),
        )?;
        assert!(keys(&dir, &invalid, now, false).is_err());
        assert!(!dir.exists());
        keys(&dir, &config, now, false)?;
        assert!(keys(&dir, &config, now, false).is_err());
        let bootstrap = dir.join("delivery.json");
        let release = dir.join("release");
        let path = temp.path().join("manifest.json");
        let manifest = MANIFEST;
        fs::write(&path, manifest)?;
        let digest = encode_hex(sha256_bytes(manifest.as_bytes()));
        let issue = |sha: &str| sign(&release, &bootstrap, &path, sha, Some(1), "release-1", now);
        assert!(issue("unapproved").is_err());
        let other = temp.path().join("other");
        keys(&other, &config, now, false)?;
        assert!(sign(
            &release,
            &other.join("delivery.json"),
            &path,
            &digest,
            Some(1),
            "release-1",
            now
        )
        .is_err());
        assert!(!path.with_file_name("update.json").exists());
        fs::remove_file(dir.join("root.pk8"))?;
        issue(&digest)?;
        let update = fs::read(path.with_file_name("update.json"))?;
        let (app, _) = DeliveryBootstrap::parse_for_launch(&fs::read(&bootstrap)?)?;
        let config = app.into_host_config(
            temp.path().join("store"),
            temp.path().to_owned(),
            Schema {
                min_read: 1,
                max_read: 1,
                writes: 1,
            },
            Default::default(),
        );
        let mut host = HostSession::launch(config, PriorTermination::Unknown)?;
        assert_eq!(host.stage_metadata_json(&update, now)?.0.sequence, 1);
        fs::remove_file(path.with_file_name("update.json"))?;
        assert!(issue(&digest).is_err());
        Ok(())
    }

    #[test]
    fn an_update_names_the_plan_its_host_features_describe() -> Result<()> {
        for (host, target) in FEATURE_HOSTS.iter().zip(["macos-arm64", "android-arm64"]) {
            names_its_plan(host, target)?;
        }
        Ok(())
    }

    fn names_its_plan(host: &exact_delivery::FeatureHost, target: &str) -> Result<()> {
        let (name, asset) = (host.name, host.asset);
        let temp = tempfile::tempdir()?;
        let config = temp.path().join("input.json");
        let table = format!(r#","{name}.routes#a""#);
        let linked = format!(r#""{name}","{name}.field"{table}"#);
        fs::write(
            &config,
            format!(
                r#"{{"domain":"example.app","channel":"stable","origin":"https://example.com","target":"{target}","runtime_abi":1,"plan_format":7,"schema_version":1,"linked_capabilities":[{linked}]}}"#
            ),
        )?;
        let now = 10000;
        let dir = temp.path().join("private");
        keys(&dir, &config, now, false)?;
        let path = temp.path().join("manifest.json");
        let plan = sha256_bytes(b"plan");
        let bound = |digests: &[[u8; 32]]| {
            let names = digests
                .iter()
                .map(|d| format!(r#","{}{}""#, host.plan, encode_hex(*d)));
            let blob = format!(r#"{{"sha256":{:?},"bytes":4}}"#, plan.to_vec());
            format!(
                r#"{{"target":"{target}","runtime_abi":1,"plan_format":7,"grants":[],"linked_capabilities":[{linked}{}],"schema":{{"min_read":1,"max_read":1,"writes":1}},"assets":{{"{asset}":{blob}}}}}"#,
                names.collect::<String>()
            )
        };
        let mut seq = 0;
        let update = path.with_file_name("update.json");
        let mut issue = |manifest: String| {
            fs::write(&path, &manifest)?;
            seq += 1;
            let digest = encode_hex(sha256_bytes(manifest.as_bytes()));
            sign(
                &dir.join("release"),
                &dir.join("delivery.json"),
                &path,
                &digest,
                Some(seq),
                "r",
                now,
            )
        };
        let other = sha256_bytes(b"other");
        for refused in [&[][..], &[other], &[plan, other]] {
            let error = issue(bound(refused)).unwrap_err().to_string();
            assert!(error.contains(&format!("another {asset}")), "{error}");
        }
        let unlisted = bound(&[plan]).replace(&format!(r#""{name}","#), "");
        let error = issue(unlisted).unwrap_err().to_string();
        assert!(error.contains(&format!("with {name}")), "{error}");
        if name == exact_delivery::MAC_HOST {
            let error = issue(bound(&[plan]).replace(&table, "")).unwrap_err();
            assert!(error.to_string().contains("route settings"), "{error}");
        }
        issue(bound(&[plan]))?;
        fs::remove_file(&update)?;
        // The list also names each file built with the plan, so an older one is refused.
        for file in host.files.iter().filter(|file| file.asset != asset) {
            let named = format!(r#""{}{}#{}""#, host.plan, file.asset, encode_hex(plan));
            let with = |cap: &str, digest: [u8; 32]| {
                let blob = format!(
                    r#""{}":{{"sha256":{:?},"bytes":4}}"#,
                    file.asset,
                    digest.to_vec()
                );
                bound(&[plan])
                    .replace(r#"],"schema""#, &format!(r#"{cap}],"schema""#))
                    .replace(r#""assets":{"#, &format!(r#""assets":{{{blob},"#))
            };
            let named = format!(",{named}");
            for refused in [with("", plan), with(&named, other)] {
                let error = issue(refused).unwrap_err().to_string();
                assert!(error.contains("a file built with it"), "{error}");
            }
            issue(with(&named, plan))?;
            fs::remove_file(&update)?;
        }
        Ok(())
    }
}
