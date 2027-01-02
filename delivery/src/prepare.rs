//! Compare one proposed update to one recovery snapshot (LLP 1209.002.000 D3).
use crate::directory::Directory;
use crate::host::{SignedUpdateMetadata, BUNDLE_JSON_LIMIT, METADATA_JSON_LIMIT};
use crate::{
    check_beta_ota_evolution, check_envelope, encode_hex, record, transfer_blob, validated_blobs,
    verify_blob, verify_head, Blob, BundleManifest, DeliveryBootstrap, Error, EvolutionManifest,
    ReleaseId, Result, Schema,
};
use exact_trust::{
    sha256_bytes, verify_update, RingEd25519Verifier, RootMetadata, TrustError, TrustState,
    VerifierPolicy,
};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

mod roots;
pub use roots::RootList;

pub const IOS_PICTURES: &str = "host.ios.v1.pictures";
pub const IOS_RELEASE_ICONS: &str = "host.ios.v1.release_icons";
pub const MAC_PICTURES: &str = "host.macos.v1.release_pictures";

mod macos;
pub use macos::{
    mac_build, mac_embedded_plan, mac_manifest, mac_saved_states, publish_mac, MAC_TARGET,
};

#[cfg(unix)]
mod sets;
#[cfg(unix)]
pub use sets::{release_set, SetReceipt};

pub struct Comparison {
    pub target: String,
    pub recovery: ReleaseId,
    pub release: Option<ReleaseId>,
    pub bootstrap_sha256: String,
    pub manifest_sha256: String,
    pub manifest_bytes: u64,
    pub comparison: String,
    pub files: Vec<(PathBuf, Blob)>,
    pub saved_states: bool,
    /// The newest root in the releases compared.
    pub root: String,
}

/// The record digest binds the operator's approval to the build whose
/// evaluator accepts the verified candidate bytes.
pub trait PlanCheck {
    fn record_sha256(&self) -> [u8; 32];
    /// The verified `app.ibc` carries the grants that the installed app must support.
    fn verify(
        &self,
        route: Option<&str>,
        bootstrap_sha256: &str,
        prior: &[u8],
        plan: (&str, &[u8]),
        script: Option<&[u8]>,
    ) -> std::result::Result<(), String>;
}

/// Read the start of a candidate file only when the plan needs to identify its format.
pub type AssetPrefix<'a> = dyn Fn(Blob) -> std::result::Result<Vec<u8>, String> + 'a;

/// Checks supplied by the toolchain that reads the plans. Installed host admission uses
/// the embedded plan; persisted-state admission also compares every rollback candidate.
#[derive(Clone, Copy)]
pub struct PlanNeeds {
    /// The candidate, the installed plan and whether its release brought `app.ibc`, one of the
    /// candidate's plans by name, its bytecode, and the newest release's plan. `false` if the
    /// toolchain cannot read the candidate's plan.
    pub installed: fn(
        &BundleManifest,
        (&[u8], bool),
        (&str, &[u8]),
        Option<&[u8]>,
        Option<&[u8]>,
        &AssetPrefix<'_>,
    ) -> std::result::Result<bool, String>,
    pub persisted: fn(&[u8], &[u8], Option<&[u8]>) -> std::result::Result<bool, String>,
}

fn check_saved_states(
    prior: (&Directory, &BundleManifest),
    next: (&Directory, &BundleManifest),
    newest: Option<(&Directory, &BundleManifest)>,
    needs: PlanNeeds,
) -> Result<bool> {
    let mut checked = true;
    let mut found = false;
    for name in crate::plan_asset_names(next.1).filter(|name| prior.1.assets.contains_key(*name)) {
        found = true;
        let latest = newest
            .filter(|(_, m)| m.assets.contains_key(name))
            .map(|(dir, m)| asset(dir, m, name))
            .transpose()?;
        checked = (needs.persisted)(
            &asset(prior.0, prior.1, name)?,
            &asset(next.0, next.1, name)?,
            latest.as_deref(),
        )
        .map_err(invalid)?
            && checked;
    }
    Ok(found && checked)
}

/// Returns whether the saved states were compared and whether every plan was read.
fn check_plan_needs(
    prior: (&Directory, &BundleManifest),
    next: (&Directory, &BundleManifest),
    needs: PlanNeeds,
    build: Option<(&dyn PlanCheck, &str, Option<&str>)>,
    newest: Option<(&Directory, &BundleManifest)>,
) -> Result<(bool, bool)> {
    let ibc = next
        .1
        .assets
        .contains_key("app.ibc")
        .then(|| asset(next.0, next.1, "app.ibc"))
        .transpose()?;
    let plans: Vec<_> = crate::plan_asset_names(next.1).collect();
    // An iOS app opens one of these plans. The manifest does not tell which.
    let unread = |name: &&String| name.ends_with(".plan") && !plans.contains(&name.as_str());
    let mut files = next.1.assets.keys();
    if let Some(name) = files.find(unread).filter(|_| next.1.target == "ios-arm64") {
        return Err(invalid(format!(
            "No iOS app opens {name} and no check covers it. Remove it from the manifest."
        )));
    }
    if build.is_some() && plans.is_empty() {
        return Err(Error::MissingAsset("hello.plan".into()));
    }
    let mut read_all = !plans.is_empty();
    for &name in &plans {
        let read = |(dir, m): (&Directory, &BundleManifest)| {
            (m.assets.contains_key(name))
                .then(|| asset(dir, m, name))
                .transpose()
        };
        let old = read(prior)?.unwrap_or_default();
        let latest = newest.map(read).transpose()?.flatten();
        let plan = asset(next.0, next.1, name)?;
        if let Some((build, base, route)) = build {
            build
                .verify(route, base, &old, (name, &plan), ibc.as_deref())
                .map_err(invalid)?;
        }
        read_all &= (needs.installed)(
            next.1,
            (&old, prior.1.assets.contains_key("app.ibc")),
            (name, &plan),
            ibc.as_deref(),
            latest.as_deref(),
            &|blob| {
                let file = open(next.0, &encode_hex(blob.sha256)).map_err(|e| e.to_string())?;
                let mut prefix = Vec::new();
                file.take(32)
                    .read_to_end(&mut prefix)
                    .map_err(|e| e.to_string())?;
                Ok(prefix)
            },
        )
        .map_err(invalid)?;
    }
    if plans.is_empty() && ibc.is_some() {
        (needs.installed)(
            next.1,
            (&[], false),
            ("", &[]),
            ibc.as_deref(),
            None,
            &|_| Ok(Vec::new()),
        )
        .map_err(invalid)?;
    }
    Ok((check_saved_states(prior, next, newest, needs)?, read_all))
}

fn invalid(message: impl Into<String>) -> Error {
    Error::Io(io::Error::new(io::ErrorKind::InvalidData, message.into()))
}

pub fn open_input(path: &Path) -> Result<File> {
    record::open(path)?.ok_or_else(|| Error::MissingAsset(path.display().to_string()))
}

fn bounded(file: File, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    match bytes.len() {
        n if n <= limit => Ok(bytes),
        _ if limit == BUNDLE_JSON_LIMIT => Err(invalid("release document exceeds 64 MiB")),
        bytes => Err(Error::OversizedMetadata { bytes, limit }),
    }
}

fn input(path: &Path) -> Result<Vec<u8>> {
    bounded(open_input(path)?, METADATA_JSON_LIMIT)
}

fn blobs(path: &Path) -> Result<Directory> {
    Directory::open(path.parent().unwrap_or(Path::new(".")))?
        .child("blobs")?
        .ok_or_else(|| Error::MissingAsset("blobs".into()))
}

fn open(dir: &Directory, name: &str) -> Result<File> {
    dir.open_file(name, false)?
        .ok_or_else(|| Error::MissingAsset(name.into()))
}

fn evolution(dir: &Directory, m: &BundleManifest) -> Result<EvolutionManifest> {
    Ok(serde_json::from_slice(&asset(dir, m, "evolution.json")?)?)
}

fn configuration(app: &DeliveryBootstrap) -> crate::host::HostConfig {
    let v = app.schema_version;
    let schema = Schema {
        min_read: v,
        max_read: v,
        writes: v,
    };
    app.into_host_config(PathBuf::new(), PathBuf::new(), schema, Default::default())
}

/// The roots after the one that `state` holds. A published chain serves every install, so it
/// can name earlier roots, and the host skips those (LLP 1172.014 E3). Like the host, this counts
/// the whole chain first, so a chain that is too long stays whole and its verification refuses it.
fn after_held<'a>(state: &TrustState, chain: &'a [&'a [u8]]) -> &'a [&'a [u8]] {
    if chain.len() > exact_trust::MAX_ROOT_STEPS {
        return chain;
    }
    let earlier = |(back, root): (usize, &&[u8])| {
        exact_trust::parse_root(root).is_ok_and(|(_, root)| {
            Some(root.version) == state.root_version.checked_sub(back as u64 + 1)
                && (&root.domain, &root.channel) == (&state.domain, &state.channel)
        })
    };
    let held = chain.iter().position(|root| *root == state.root_bytes);
    let held = held.filter(|&end| chain[..end].iter().rev().enumerate().all(earlier));
    &chain[held.map_or(0, |at| at + 1)..]
}

/// Refuses a chain that an app with root `held` cannot follow because it starts too late.
fn check_reach(held: u64, chain: &[String]) -> Result<()> {
    match chain.first().and_then(version) {
        Some(first) if first > held.saturating_add(1) => Err(Error::Envelope(format!(
            "the candidate's roots start at root {first}, too late for installed apps that hold root {held}. These installs need a new binary, with an origin of its own"
        ))),
        _ => Ok(()),
    }
}

fn version(root: &String) -> Option<u64> {
    Some(exact_trust::parse_root(root.as_bytes()).ok()?.1.version)
}

/// An app can hold the newest root of the release before. A release that neither names that root
/// nor starts at the one after it would leave the app behind. The signatures between the two are
/// checked when the candidate is verified from the trust that the earlier release left.
fn check_history(prior: &[String], next: &[String]) -> Result<()> {
    let Some(last) = prior.last() else {
        // That release is from before the first renewal, also when a later root verifies it.
        return check_reach(1, next);
    };
    if next.contains(last) {
        return Ok(());
    }
    let held = version(last).unwrap_or(0);
    check_reach(held, next)?;
    if next.first().and_then(version) == held.checked_add(1) {
        return Ok(());
    }
    Err(Error::Envelope(
        "the candidate lacks the newest root of the release before it; sign with the newest roots.json".into(),
    ))
}

/// Verifies a candidate for the installs of one binary, which can still hold its root.
fn admit(
    state: &TrustState,
    metadata: &SignedUpdateMetadata,
    at: u64,
) -> Result<exact_trust::VerifiedOutcome> {
    check_reach(state.root_version, &metadata.root_chain)?;
    let policy = VerifierPolicy::app(state.targets_seq_floor);
    authenticate(state, metadata, at, policy).map_err(|error| match error {
        Error::Trust(TrustError::SequenceRange { seq, end }) => Error::Envelope(format!(
            "the candidate has sequence {seq}, and an installed app takes none from {end} until the root is renewed. Sign it again with exact sign, which chooses the sequence"
        )),
        Error::Trust(TrustError::ChainTooLong { steps, max }) => Error::Envelope(format!(
            "the candidate names {steps} roots, and an installed app accepts no more than {max}. Sign it again with exact sign"
        )),
        error => error,
    })
}

fn authenticate(
    state: &TrustState,
    metadata: &SignedUpdateMetadata,
    at: u64,
    policy: VerifierPolicy,
) -> Result<exact_trust::VerifiedOutcome> {
    let chain: Vec<_> = metadata.root_chain.iter().map(String::as_bytes).collect();
    verify_update(
        state,
        Some(at),
        after_held(state, &chain),
        metadata.timestamp.as_deref().map(str::as_bytes),
        metadata.targets.as_bytes(),
        &RingEd25519Verifier,
        policy,
    )
    .map_err(|e| Error::Trust(e.error))
}

/// The root that an app holds after it takes this release.
fn held_root(verified: &exact_trust::VerifiedOutcome) -> Result<String> {
    String::from_utf8(verified.next_state.root_bytes.clone()).map_err(|e| invalid(e.to_string()))
}

fn issued_at(meta: &SignedUpdateMetadata) -> Result<u64> {
    match &meta.timestamp {
        Some(ts) => exact_trust::parse_timestamp(ts.as_bytes()).map(|(_, t)| t.issued_at),
        None => exact_trust::parse_targets(meta.targets.as_bytes()).map(|(_, t)| t.issued_at),
    }
    .map_err(Error::Trust)
}

// A recovery snapshot can outlive its short-lived timestamp. Authenticate it only
// as historical evidence. A candidate always has to pass with the current clock.
fn historical(
    state: &TrustState,
    meta: &SignedUpdateMetadata,
    now: u64,
) -> Result<exact_trust::VerifiedOutcome> {
    let issued = issued_at(meta)?;
    if issued > now {
        return Err(Error::Schema("recovery snapshot is dated in the future"));
    }
    // It can have any sequence, also the one that the binary names as its floor. Its successor has
    // to pass the floor and the limit of the root.
    let state = TrustState {
        targets_seq_floor: 0,
        targets_sha256: [0; 32],
        ..state.clone()
    };
    authenticate(&state, meta, issued, Default::default())
}

fn content(
    dir: &Directory,
    manifest: &BundleManifest,
    dest: Option<&Path>,
) -> Result<Vec<(PathBuf, Blob)>> {
    let mut files = Vec::new();
    for &blob in validated_blobs(&manifest.assets)? {
        let name = encode_hex(blob.sha256);
        let reader = open(dir, &name)?;
        if let Some(root) = dest {
            let path = PathBuf::from("blobs").join(&name);
            let mut file = File::create_new(root.join(&path))?;
            transfer_blob(reader, blob, &mut file)?;
            file.sync_all()?;
            files.push((path, blob));
        } else {
            verify_blob(reader, blob)?;
        }
    }
    Ok(files)
}

fn check_advance(
    id: ReleaseId,
    prior: &SignedUpdateMetadata,
    verified: &exact_trust::VerifiedOutcome,
    release: ReleaseId,
    metadata: &SignedUpdateMetadata,
    now: u64,
) -> Result<()> {
    if release.sequence <= id.sequence {
        return Err(Error::Schema("candidate must follow the recovery sequence"));
    }
    check_history(&prior.root_chain, &metadata.root_chain)?;
    authenticate(&verified.next_state, metadata, now, Default::default())?;
    Ok(())
}

fn check_data(
    v: u32,
    old: &BundleManifest,
    new: &BundleManifest,
    old_state: &EvolutionManifest,
    new_state: &EvolutionManifest,
) -> Result<()> {
    if !new.schema.reads(v)
        || !old.schema.reads(v)
        || !old.schema.reads(new.schema.writes)
        || !new.schema.reads(old.schema.writes)
    {
        return Err(Error::Schema(
            "candidate and recovery must read each other's writes and the embedded schema",
        ));
    }
    check_beta_ota_evolution(old_state, new_state)
        .and_then(|_| check_beta_ota_evolution(new_state, old_state))
        .map_err(|e| Error::Envelope(format!("incompatible persisted state: {e:?}")))?;
    Ok(())
}

fn clock() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|t| t.as_secs())
        .map_err(|_| Error::Trust(TrustError::ClockUnavailable))
}

fn asset(dir: &Directory, m: &BundleManifest, name: &str) -> Result<Vec<u8>> {
    let blob = *m
        .assets
        .get(name)
        .ok_or_else(|| Error::MissingAsset(name.into()))?;
    if name == "app.exact" && blob.bytes > BUNDLE_JSON_LIMIT as u64 {
        return Err(Error::Envelope("oversized Linux package".into()));
    }
    let file = open(dir, &encode_hex(blob.sha256))?;
    if name == "evolution.json" {
        let bytes = bounded(file, METADATA_JSON_LIMIT)?;
        verify_blob(&bytes[..], blob)?;
        return Ok(bytes);
    }
    // Binary assets stream to the manifest length. Do not reserve an unverified size.
    let mut bytes = Vec::new();
    transfer_blob(file, blob, &mut bytes)?;
    Ok(bytes)
}

/// A build without the reader can show only the bytes it shipped.
pub fn bundled_picture(bundle: &Path, name: &str, blob: Blob) -> bool {
    open_input(&bundle.join(name))
        .and_then(|file| verify_blob(file, blob))
        .is_ok()
}

/// The candidate build lists every reader it links. Check the plans against
/// the readers the binary has, and sign exactly the list that passed.
pub fn retain_picture_readers(
    app: &DeliveryBootstrap,
    listed: &mut std::collections::BTreeSet<String>,
) -> bool {
    let readers: &[&str] = match app.target.as_str() {
        "ios-arm64" => &[IOS_PICTURES, IOS_RELEASE_ICONS],
        MAC_TARGET => &[MAC_PICTURES],
        _ => return false,
    };
    let mut changed = false;
    for &reader in readers {
        if !app.linked_capabilities.contains(reader) {
            changed |= listed.remove(reader);
        }
    }
    changed
}

/// A signed manifest must pass unchanged on the device. If the signer
/// targeted another build, name the file that needs the missing reader.
fn signed_candidate(
    verified: &exact_trust::VerifiedOutcome,
    bytes: &[u8],
    app: &DeliveryBootstrap,
    envelope: &crate::BinaryEnvelope,
    candidate: &Path,
    needs: PlanNeeds,
) -> Result<(ReleaseId, BundleManifest)> {
    match verify_head(verified, bytes, envelope) {
        Err(Error::Envelope(why)) if why.starts_with("capability ") => {
            let mut manifest: BundleManifest = serde_json::from_slice(bytes)?;
            if retain_picture_readers(app, &mut manifest.linked_capabilities) {
                let dir = blobs(candidate)?;
                let files = (&dir, &manifest);
                if check_plan_needs(files, files, needs, None, None)?.1 {
                    check_envelope(&manifest, envelope)?;
                    return Err(invalid(format!("{why}. Run exact push --check and sign its digest with the shipped delivery.json.")));
                }
            }
            Err(Error::Envelope(why))
        }
        result => result,
    }
}

/// With no destination, the candidate is an unsigned bundle manifest. Staging
/// accepts a signed head and the digest of the earlier comparison.
pub fn compare(
    bootstrap: &Path,
    recovery: &Path,
    candidate: &Path,
    stage: Option<(&str, PathBuf)>,
) -> Result<Comparison> {
    let linux = "Use a publisher with Linux support.";
    let needs = PlanNeeds {
        installed: |_, _, _, _, _, _| Ok(false),
        persisted: |_, _, _| Ok(false),
    };
    compare_with(
        bootstrap,
        recovery,
        candidate,
        stage,
        None,
        needs,
        |_, _, _| Err(linux.into()),
    )
}

/// Keep plan checks in the toolchain that supplies each host.
pub fn compare_with(
    bootstrap: &Path,
    recovery: &Path,
    candidate: &Path,
    stage: Option<(&str, PathBuf)>,
    ios: Option<&dyn PlanCheck>,
    needs: PlanNeeds,
    validate: impl FnOnce(
        &DeliveryBootstrap,
        (&BundleManifest, &[u8]),
        (&BundleManifest, &[u8]),
    ) -> std::result::Result<(), String>,
) -> Result<Comparison> {
    let now = clock()?;
    let raw = input(bootstrap)?;
    let (app, _) = DeliveryBootstrap::parse_for_launch(&raw)?;
    let linux = app.target.starts_with("linux-x86_64/");
    if !linux
        && !matches!(
            app.target.as_str(),
            "ios-arm64" | "android-arm64" | MAC_TARGET
        )
    {
        return Err(Error::Envelope(format!(
            "unsupported update target {}",
            app.target
        )));
    }
    let config = configuration(&app);
    let state = config.bootstrap.into_trust_state();
    let prior: SignedUpdateMetadata = serde_json::from_slice(&input(recovery)?)?;
    let verified = historical(&state, &prior, now)?;
    let (id, old) = verify_head(&verified, prior.manifest.as_bytes(), &config.envelope)?;
    let source = blobs(recovery)?;
    content(&source, &old, None)?;

    let bytes = input(candidate)?;
    let signed = stage
        .as_ref()
        .map(|_| serde_json::from_slice::<SignedUpdateMetadata>(&bytes))
        .transpose()?;
    let adjusted;
    let mut full = None;
    let mut manifest_bytes = signed
        .as_ref()
        .map_or(&bytes[..], |m| m.manifest.as_bytes());
    let mut root = held_root(&verified)?;
    let (release, mut new) = if let Some(metadata) = &signed {
        let current = admit(&state, metadata, now)?;
        let (release, manifest) = signed_candidate(
            &current,
            manifest_bytes,
            &app,
            &config.envelope,
            candidate,
            needs,
        )?;
        check_advance(id, &prior, &verified, release, metadata, now)?;
        root = held_root(&current)?;
        (Some(release), manifest)
    } else {
        let mut m: BundleManifest = serde_json::from_slice(manifest_bytes)?;
        let listed = m.linked_capabilities.clone();
        if retain_picture_readers(&app, &mut m.linked_capabilities) {
            full = Some(listed);
            adjusted = serde_json::to_vec(&m)?;
            manifest_bytes = &adjusted;
        }
        check_envelope(&m, &config.envelope)?;
        (None, m)
    };
    let src = blobs(candidate)?;
    let base = sha256_bytes(&raw);
    let bootstrap_sha256 = encode_hex(base);
    if ios.is_some() && app.target != "ios-arm64" {
        return Err(invalid("select an iOS bootstrap for --ios-build"));
    }
    if linux {
        if std::iter::once(id)
            .chain(release)
            .any(|r| !(1..=exact_trust::MAX_SEQUENCE).contains(&r.sequence))
        {
            return Err(Error::Schema(
                "Linux sequences must be positive and below 2^53",
            ));
        }
        validate(
            &app,
            (&old, &asset(&source, &old, "app.exact")?),
            (&new, &asset(&src, &new, "app.exact")?),
        )
        .map_err(Error::Envelope)?;
    } else if app.target == MAC_TARGET {
        for manifest in [&old, &new] {
            macos::check_files(&app, manifest)?;
            if manifest.schema.writes != app.schema_version
                || !manifest.schema.reads(app.schema_version)
            {
                return Err(Error::Schema("keep the shipped Mac data schema"));
            }
        }
    } else {
        check_data(
            app.schema_version,
            &old,
            &new,
            &evolution(&source, &old)?,
            &evolution(&src, &new)?,
        )?;
    }
    let (saved_states, read) = check_plan_needs(
        (&source, &old),
        (&src, &new),
        needs,
        ios.map(|build| (build, bootstrap_sha256.as_str(), None)),
        None,
    )?;
    // Only a plan that was read shows that no picture needs the omitted readers.
    if let Some(listed) = full.filter(|_| !read) {
        new.linked_capabilities = listed;
        check_envelope(&new, &config.envelope)?;
    }

    let digest = sha256_bytes(manifest_bytes);
    let mut comp = base.to_vec();
    comp.extend(id.sequence.to_be_bytes());
    comp.extend(id.manifest_sha256);
    comp.extend(digest);
    if let Some(build) = ios {
        comp.extend(build.record_sha256());
    }
    let comparison = encode_hex(sha256_bytes(&comp));
    let mut files = vec![];
    if let Some((expected, out)) = stage {
        if expected != comparison {
            return Err(Error::CompatibilityReceipt);
        }
        let parent = out
            .parent()
            .ok_or_else(|| io::Error::other("use a new staging directory"))?;
        let temp = tempfile::tempdir_in(parent)?;
        fs::create_dir(temp.path().join("blobs"))?;
        files = content(&src, &new, Some(temp.path()))?;
        record::sync_dir(&temp.path().join("blobs"))?;
        record::write_bytes(&temp.path().join("candidate.json"), &bytes)?;
        admit(&state, signed.as_ref().unwrap(), clock()?)?;
        // create_dir reserves this exact destination even against a second writer.
        fs::create_dir(&out)?;
        if let Err(e) = fs::rename(temp.path().join("blobs"), out.join("blobs")) {
            let _ = fs::remove_dir(&out);
            return Err(e.into());
        }
        if let Err(e) = fs::rename(
            temp.path().join("candidate.json"),
            out.join("candidate.json"),
        ) {
            let _ = fs::rename(out.join("blobs"), temp.path().join("blobs"));
            let _ = fs::remove_dir(&out);
            return Err(e.into());
        }
        files.push((
            PathBuf::from("candidate.json"),
            Blob {
                sha256: sha256_bytes(&bytes),
                bytes: bytes.len() as u64,
            },
        ));
        for (path, _) in &mut files {
            *path = out.join(&*path);
        }
    } else {
        content(&src, &new, None)?;
    }
    Ok(Comparison {
        root,
        saved_states,
        target: app.target,
        recovery: id,
        release,
        bootstrap_sha256,
        manifest_sha256: encode_hex(digest),
        manifest_bytes: manifest_bytes.len() as u64,
        comparison,
        files,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use exact_trust::*;

    #[test]
    fn a_release_keeps_or_passes_the_newest_root_before_it() {
        let key = PublicKeyEntry {
            key_id: key_id(&[1; 32]),
            public_key: [1; 32],
        };
        let role = RoleKeys {
            threshold: 1,
            keys: vec![key.clone()],
        };
        let root = |version| {
            let root = RootMetadata {
                domain: "example.app".into(),
                channel: "stable".into(),
                version,
                issued_at: 1,
                expires_at: 2,
                freshness: FreshnessPolicy::Automated { max_age_secs: 1 },
                max_targets_validity: 1,
                root: role.clone(),
                targets: role.clone(),
                timestamp: role.clone(),
            };
            let signature = SignatureEntry {
                key_id: key.key_id.clone(),
                signature: [0; 64],
            };
            encode_envelope(&serialize_root(&root), &[signature])
        };
        let chain = |versions: &[u64]| versions.iter().copied().map(root).collect::<Vec<_>>();
        let follows = |prior: &[u64], next: &[u64]| check_history(&chain(prior), &chain(next));
        for (prior, next) in [(&[][..], &[][..]), (&[2], &[2, 3]), (&[2], &[3, 4])] {
            follows(prior, next).unwrap();
        }
        for next in [&[][..], &[2], &[5], &[4, 5]] {
            assert_eq!(follows(&[2, 3], next).is_ok(), next == [4, 5], "{next:?}");
        }
        // A release without a chain can have reached apps that hold root 1.
        for (prior, next) in [(&[][..], &[3, 4][..]), (&[2, 3], &[5])] {
            let error = follows(prior, next).unwrap_err().to_string();
            assert!(error.contains("need a new binary"), "{error}");
        }
    }
}
