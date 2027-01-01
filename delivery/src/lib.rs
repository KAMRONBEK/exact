//! Signed release verification and optional local delivery (LLP 1172.014).
#![forbid(unsafe_code)]

#[cfg(test)]
extern crate self as exact_delivery;

use exact_trust::{sha256_bytes, TrustError};
pub use exact_trust::{verify_release, verify_root_chain, VerifiedOutcome, VerifiedRoot};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read, Write};

mod evolution;
pub use evolution::{
    check_beta_ota_evolution, check_plan_format_contract, CollectionEvolutionEntry,
    EvolutionManifest, EvolutionRefusal, OtaEvolutionVerdict, PlanFormatContract,
    PlanTableRequirements, VersionRange,
};

// Only the desktop tools prepare releases and symbolicate faults. Even
// stripped functions can change the layout of the app's delivery archive.
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub use evolution::check_ga_ota_evolution;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
mod faults;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub use faults::{
    symbolicate, validate_telemetry_tag_key, FaultKind, FaultRecord, FaultSinkQueue,
    ReleaseIdentity, RollbackEvent, RollbackReason, SafeModeRefusal, SymbolArchive, SymbolLocation,
    SymbolicatedFault, SymbolicationError, TelemetryRing, TelemetrySample,
};
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
pub mod prepare;

#[cfg(not(target_arch = "wasm32"))]
mod boot;
#[cfg(not(target_arch = "wasm32"))]
mod directory;
#[cfg(not(target_arch = "wasm32"))]
pub mod host;
#[cfg(not(target_arch = "wasm32"))]
mod record;
#[cfg(not(target_arch = "wasm32"))]
mod store;

#[cfg(not(target_arch = "wasm32"))]
pub use assets::{Asset, Generation};
#[cfg(not(target_arch = "wasm32"))]
pub use boot::{BootId, CrashMarker, Launch, PriorTermination, SuspendError, SuspendedLaunch};
#[cfg(not(target_arch = "wasm32"))]
pub use store::{Delivery, Selection};
#[cfg(not(target_arch = "wasm32"))]
mod assets;

pub type BlobDigest = [u8; 32];
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct BinaryEnvelope {
    pub target: String,
    pub runtime_abi: u32,
    pub plan_format: u32,
    pub grants: BTreeSet<String>,
    pub linked_capabilities: BTreeSet<String>,
    pub min_schema_version: u32,
    pub embedded_bundle_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_format_contract: Option<PlanFormatContract>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Schema {
    pub min_read: u32,
    pub max_read: u32,
    pub writes: u32,
}

impl Schema {
    pub fn reads(self, version: u32) -> bool {
        (self.min_read..=self.max_read).contains(&version)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Blob {
    pub sha256: BlobDigest,
    pub bytes: u64,
}

#[derive(Clone)]
pub struct EmbeddedBundle {
    pub directory: std::path::PathBuf,
    pub schema: Schema,
    pub assets: std::sync::Arc<dyn EmbeddedAssets>,
}

/// The immutable binary receipt supplies individual entries and a bulk view for maintenance.
pub trait EmbeddedAssets: Send + Sync {
    fn get(&self, name: &str) -> Option<Blob>;
    fn entries(&self) -> Box<dyn Iterator<Item = (&str, Blob)> + '_>;
}

impl EmbeddedAssets for BTreeMap<String, Blob> {
    fn get(&self, name: &str) -> Option<Blob> {
        BTreeMap::get(self, name).copied()
    }

    fn entries(&self) -> Box<dyn Iterator<Item = (&str, Blob)> + '_> {
        Box::new(self.iter().map(|(name, blob)| (name.as_str(), *blob)))
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BundleManifest {
    pub target: String,
    pub runtime_abi: u32,
    pub plan_format: u32,
    pub grants: BTreeSet<String>,
    pub linked_capabilities: BTreeSet<String>,
    pub schema: Schema,
    pub assets: BTreeMap<String, Blob>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan_requirements: Option<PlanTableRequirements>,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct ReleaseId {
    pub sequence: u64,
    #[serde(with = "digest_hex")]
    pub manifest_sha256: BlobDigest,
}

pub use digest_hex::{decode as decode_hex, encode as encode_hex};

mod digest_hex {
    use super::BlobDigest;
    use serde::{de, Deserializer, Serializer};

    pub(crate) fn with_hex<R>(digest: BlobDigest, f: impl FnOnce(&str) -> R) -> R {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut buf = [0u8; 64];
        for (i, &b) in digest.iter().enumerate() {
            buf[i * 2] = HEX[(b >> 4) as usize];
            buf[i * 2 + 1] = HEX[(b & 0xf) as usize];
        }
        f(std::str::from_utf8(&buf).expect("ascii hex"))
    }

    pub fn encode(digest: BlobDigest) -> String {
        with_hex(digest, str::to_owned)
    }

    pub fn serialize<S: Serializer>(digest: &BlobDigest, out: S) -> Result<S::Ok, S::Error> {
        with_hex(*digest, |s| out.serialize_str(s))
    }

    pub fn decode(text: &str) -> Option<BlobDigest> {
        let bytes = text.as_bytes();
        if bytes.len() != 64 {
            return None;
        }
        let nib = |b: u8| match b {
            b'0'..=b'9' => Some(b - b'0'),
            b'a'..=b'f' => Some(b - b'a' + 10),
            _ => None,
        };
        let mut digest = [0u8; 32];
        for (slot, p) in digest.iter_mut().zip(bytes.chunks_exact(2)) {
            *slot = (nib(p[0])? << 4) | nib(p[1])?;
        }
        Some(digest)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<BlobDigest, D::Error> {
        struct Visitor;
        impl de::Visitor<'_> for Visitor {
            type Value = BlobDigest;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a 64-character lowercase hexadecimal SHA-256 digest")
            }
            fn visit_str<E: de::Error>(self, v: &str) -> Result<BlobDigest, E> {
                decode(v).ok_or_else(|| E::custom("expected a hexadecimal SHA-256 digest"))
            }
        }
        input.deserialize_str(Visitor)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub enum ActiveRelease {
    Embedded,
    Staged(ReleaseId),
}

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct QuarantinedRelease {
    pub release: ReleaseId,
    pub reason: String,
}

pub struct SignedUpdate<'a> {
    pub now: Option<u64>,
    pub root_chain: &'a [&'a [u8]],
    pub timestamp: Option<&'a [u8]>,
    pub targets: &'a [u8],
    pub manifest: &'a [u8],
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("delivery I/O: {0}")]
    Io(#[from] io::Error),
    #[error("sync delivery directory; reopen the store to check the visible commit: {0}")]
    SyncDirectory(io::Error),
    #[error("delivery JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("update trust refused; check the signed metadata and clock: {0}")]
    Trust(TrustError),
    #[error("manifest length differs from signed targets; republish the exact manifest")]
    ManifestLength,
    #[error("manifest SHA-256 differs from signed targets; republish the exact manifest")]
    ManifestDigest,
    #[error("compatibility receipt differs from the verified manifest; restage the release")]
    CompatibilityReceipt,
    #[error("bundle {0} is outside the binary envelope; publish for this binary")]
    Envelope(String),
    #[error("asset path {0:?} must use nonempty relative slash-separated components")]
    AssetPath(String),
    #[error("conflicting sizes for one blob digest; correct the bundle receipt")]
    ConflictingBlobLength,
    #[error("blob length mismatch; download the declared blob again")]
    BlobLength,
    #[error("blob SHA-256 mismatch; download the declared blob again")]
    BlobDigest,
    #[error("release cannot migrate persisted state: {0}")]
    Schema(&'static str),
    #[error("release was quarantined; publish a corrected release at a new sequence")]
    Quarantined,
    #[error("release is no longer staged; discard its late completion")]
    StaleRelease,
    #[error("the selected release refused the launch input; check the requested destination")]
    LaunchRefused,
    #[error("staging predates accepted trust metadata; refresh the signed head before activation")]
    StaleTrust,
    #[error("blob is outside this staging or embedded receipt")]
    UnexpectedBlob,
    #[error("release still has missing blobs; resume staging before activation")]
    MissingBlobs,
    #[error("delivery record has an invalid launch selection; restore a valid store")]
    LaunchRecord,
    #[error("delivery store belongs to a different application or update stream")]
    StoreOwner,
    #[error("initialized delivery store lost trust.json; restore its persisted trust state")]
    MissingTrust,
    #[error("boot attempt is stale; discard its late notification")]
    StaleBoot,
    #[error("boot transition is incompatible with the current boot stage")]
    BootStage,
    #[error("boot time is outside the interval for this transition; use the first-pixel monotonic clock")]
    BootTime,
    #[error("boot attempt identity exhausted")]
    BootIdExhausted,
    #[error("asset {0:?} is absent from the opened generation")]
    MissingAsset(String),
    #[error("invalid delivery bootstrap: {0}")]
    Bootstrap(String),
    #[error("signed update metadata ({bytes} bytes) exceeds limit ({limit} bytes)")]
    OversizedMetadata { bytes: usize, limit: usize },
}

/// Unified author-facing opt-in bootstrap configuration carried in `delivery.json`
/// across Web, Apple, and Android builds (LLP 1172.014; LLP 1193 D1).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct DeliveryBootstrap {
    pub domain: String,
    pub channel: String,
    pub origin: String,
    pub root_version: u64,
    pub root_text: String,
    #[serde(default)]
    pub targets_seq_floor: u64,
    #[serde(default)]
    pub time_floor: u64,
    pub target: String,
    pub runtime_abi: u32,
    pub plan_format: u32,
    pub schema_version: u32,
    #[serde(default)]
    pub grants: BTreeSet<String>,
    #[serde(default)]
    pub linked_capabilities: BTreeSet<String>,
    #[serde(default)]
    pub min_schema_version: Option<u32>,
    #[serde(default)]
    pub embedded_bundle_id: Option<String>,
}

pub const BOOTSTRAP_LIMIT: usize = 32 * 1024;

/// Validates an update origin URL: HTTPS-only by default, with plaintext `http://`
/// permitted only on literal loopback IP addresses (`127.0.0.1` / `[::1]`).
pub fn validate_origin_url(origin: &str) -> bool {
    exact_trust::valid_origin_url(origin, true)
}

impl DeliveryBootstrap {
    /// Parses `delivery.json` and verifies its origin URL, root self-signature,
    /// expiry/clock bounds at `now_secs`, and domain/channel/version alignment.
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub fn parse_and_validate_at(
        bytes: &[u8],
        now_secs: u64,
    ) -> Result<(Self, exact_trust::RootMetadata)> {
        Self::parse_checked(bytes, Some(now_secs))
    }

    /// Applies every check of `parse_and_validate_at` except the device clock.
    /// The embedded release must launch offline even if its root has expired
    /// or the clock predates issuance. An online update can rotate an expired
    /// root only with a valid successor (LLP 1172.014 E5, LLP 1193 D1).
    pub fn parse_for_launch(bytes: &[u8]) -> Result<(Self, exact_trust::RootMetadata)> {
        Self::parse_checked(bytes, None)
    }

    fn parse_checked(
        bytes: &[u8],
        now_secs: Option<u64>,
    ) -> Result<(Self, exact_trust::RootMetadata)> {
        if bytes.len() > BOOTSTRAP_LIMIT {
            return Err(Error::Bootstrap(format!(
                "delivery.json ({} bytes) exceeds {BOOTSTRAP_LIMIT} bytes",
                bytes.len()
            )));
        }
        let cfg: Self = serde_json::from_slice(bytes)?;
        if !validate_origin_url(&cfg.origin) {
            return Err(Error::Bootstrap(
                "origin must be an HTTPS URL (or literal loopback HTTP for local testing) without credentials, query, or fragment".into(),
            ));
        }
        let text = cfg.root_text.as_bytes();
        let verifier = &exact_trust::RingEd25519Verifier;
        let policy = exact_trust::VerifierPolicy::default();
        let root = match now_secs {
            Some(now) => exact_trust::verify_root_self_signature(
                text,
                (now > 0).then_some(now),
                verifier,
                policy,
            ),
            None => exact_trust::verify_embedded_root(text, verifier, policy),
        }
        .map_err(Error::Trust)?;
        if root.domain != cfg.domain
            || root.channel != cfg.channel
            || root.version != cfg.root_version
        {
            return Err(Error::Bootstrap(
                "domain, channel, or root_version disagrees with signed root_text".into(),
            ));
        }
        Ok((cfg, root))
    }

    /// Parses and validates `delivery.json` against the current wall clock.
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    pub fn parse_and_validate(bytes: &[u8]) -> Result<(Self, exact_trust::RootMetadata)> {
        let now_secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        Self::parse_and_validate_at(bytes, now_secs)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn into_host_config(
        &self,
        store_root: std::path::PathBuf,
        embedded_dir: std::path::PathBuf,
        embedded_schema: Schema,
        embedded_assets: BTreeMap<String, Blob>,
    ) -> host::HostConfig {
        host::HostConfig {
            store_root,
            embedded_dir,
            envelope: BinaryEnvelope {
                target: self.target.clone(),
                runtime_abi: self.runtime_abi,
                plan_format: self.plan_format,
                grants: self.grants.clone(),
                linked_capabilities: self.linked_capabilities.clone(),
                min_schema_version: self.min_schema_version.unwrap_or(self.schema_version),
                embedded_bundle_id: self
                    .embedded_bundle_id
                    .clone()
                    .unwrap_or_else(|| [&*self.domain, ":", &self.channel].concat()),
                plan_format_contract: None,
            },
            embedded_schema,
            embedded_assets,
            bootstrap: host::BootstrapTrust {
                domain: self.domain.clone(),
                channel: self.channel.clone(),
                root_version: self.root_version,
                root_text: self.root_text.clone(),
                targets_seq_floor: self.targets_seq_floor,
                time_floor: self.time_floor,
            },
            schema_version: self.schema_version,
        }
    }
}

/// Verifies content after the caller has persisted the root and release results.
pub fn verify_head(
    verified: &VerifiedOutcome,
    bytes: &[u8],
    envelope: &BinaryEnvelope,
) -> Result<(ReleaseId, BundleManifest)> {
    let targets = &verified.targets;
    if u64::try_from(bytes.len()) != Ok(targets.manifest_bytes) {
        return Err(Error::ManifestLength);
    }
    if sha256_bytes(bytes) != targets.manifest_sha256 {
        return Err(Error::ManifestDigest);
    }
    let manifest: BundleManifest = serde_json::from_slice(bytes)?;
    if targets.target != envelope.target {
        return Err(Error::Envelope(format!(
            "signed target {:?}",
            targets.target
        )));
    }
    check_envelope(&manifest, envelope)?;
    validated_blobs(&manifest.assets)?;
    Ok((
        ReleaseId {
            sequence: targets.sequence,
            manifest_sha256: targets.manifest_sha256,
        },
        manifest,
    ))
}

fn feature_host(envelope: &BinaryEnvelope) -> Option<&'static FeatureHost> {
    FeatureHost::installed(&envelope.linked_capabilities)
}

/// Checks a manifest with its assets, which the receipt of an installed release leaves out.
fn check_envelope(manifest: &BundleManifest, envelope: &BinaryEnvelope) -> Result<()> {
    check_needs(manifest, envelope)?;
    #[cfg(feature = "mac-collection")]
    if envelope.linked_capabilities.contains(MAC_ORIGIN) {
        check_mac_files(&envelope.linked_capabilities, manifest).map_err(Error::Envelope)?;
    }
    // A signer built without these checks must not pass an update that they would refuse.
    #[cfg(all(
        not(feature = "mac-collection"),
        any(target_os = "macos", target_os = "linux", windows)
    ))]
    if envelope.linked_capabilities.contains(MAC_ORIGIN) {
        return Err(Error::Envelope(
            "build with the mac-collection feature to check a Mac collection".into(),
        ));
    }
    let files = feature_host(envelope).map_or(&IOS_FILES[..], |host| host.files);
    let lacks = |file: &&HostFile| {
        let kept = file.kept && envelope.linked_capabilities.contains(file.feature);
        let needs = kept || manifest.linked_capabilities.contains(file.feature);
        needs && !manifest.assets.contains_key(file.asset)
    };
    if let Some(file) = files.iter().find(lacks) {
        return Err(Error::Envelope(format!(
            "capability {} without {}",
            file.feature, file.asset
        )));
    }
    Ok(())
}

fn check_needs(manifest: &BundleManifest, envelope: &BinaryEnvelope) -> Result<()> {
    if manifest.target != envelope.target {
        return Err(Error::Envelope(format!(
            "manifest target {:?}",
            manifest.target
        )));
    }
    if manifest.runtime_abi != envelope.runtime_abi {
        return Err(Error::Envelope(format!(
            "runtime ABI {}",
            manifest.runtime_abi
        )));
    }
    if manifest.plan_format != envelope.plan_format {
        return Err(Error::Envelope(format!(
            "plan format {}",
            manifest.plan_format
        )));
    }
    if let Some(grant) = manifest.grants.difference(&envelope.grants).next() {
        return Err(Error::Envelope(format!("grant {grant}")));
    }
    let mut missing =
        missing_capabilities(&manifest.linked_capabilities, &envelope.linked_capabilities)
            .map_err(|what| {
                Error::Envelope(format!("{what}, which only a new binary can change"))
            })?;
    if let Some(cap) = missing.next() {
        return Err(Error::Envelope(format!("capability {cap}")));
    }
    if !manifest.schema.reads(manifest.schema.writes)
        || manifest.schema.writes < envelope.min_schema_version
    {
        return Err(Error::Schema(
            "manifest must read its written version within the binary schema floor",
        ));
    }
    match (&envelope.plan_format_contract, &manifest.plan_requirements) {
        (Some(host), Some(req)) => {
            check_plan_format_contract(host, req).map_err(Error::Envelope)?
        }
        (Some(_), None) => {
            return Err(Error::Envelope(
                "missing Format-7 plan_requirements for contract-checked binary".into(),
            ))
        }
        (None, _) => {}
    }
    Ok(())
}

/// List the update's requirements missing from the binary. If a fixed table or
/// extension was added, changed or removed, return its name as the error.
pub fn missing_capabilities<'a>(
    listed: &'a BTreeSet<String>,
    installed: &'a BTreeSet<String>,
) -> std::result::Result<impl Iterator<Item = &'a str>, String> {
    let changed = listed.symmetric_difference(installed);
    let named = |(what, prefix)| {
        changed
            .clone()
            .find_map(|name| Some((what, name.strip_prefix(prefix)?)))
    };
    if let Some((what, _)) = FIXED_TABLES.iter().copied().find_map(named) {
        return Err(what.to_owned());
    }
    let kinds = [("widget", IOS_WIDGET), ("live activity", IOS_ACTIVITY)];
    if let Some((what, name)) = kinds.into_iter().find_map(named) {
        let kind = name.split('#').next().unwrap_or(name);
        return Err(format!("{what} {kind}"));
    }
    let host = FeatureHost::installed(installed);
    let unlisted = host.filter(|host| !listed.contains(host.name));
    Ok(listed
        .difference(installed)
        .map(String::as_str)
        .filter(move |cap| !host.is_some_and(|host| cap.starts_with(host.plan)))
        .chain(unlisted.map(|host| host.name)))
}

pub(crate) fn blob_index<'a>(
    assets: impl IntoIterator<Item = (&'a str, Blob)>,
) -> Result<BTreeMap<BlobDigest, Blob>> {
    let mut blobs = BTreeMap::new();
    for (name, blob) in assets {
        check_asset_path(name)?;
        if let Some(previous) = blobs.insert(blob.sha256, blob) {
            if previous != blob {
                return Err(Error::ConflictingBlobLength);
            }
        }
    }
    Ok(blobs)
}

fn check_asset_path(name: &str) -> Result<()> {
    if name.split('/').any(|part| matches!(part, "" | "." | ".."))
        || name.contains(['\\', ':'])
        || name.chars().any(char::is_control)
    {
        return Err(Error::AssetPath(name.into()));
    }
    Ok(())
}

/// Streams at most the declared length plus one byte from the input.
pub fn verify_blob(input: impl Read, expected: Blob) -> Result<()> {
    transfer_blob(input, expected, io::sink())
}

pub(crate) fn transfer_blob(
    mut input: impl Read,
    expected: Blob,
    mut output: impl Write,
) -> Result<()> {
    let mut hash = Sha256::new();
    let mut remaining = expected.bytes;
    let mut buffer = [0; 16 * 1024];
    while remaining > 0 {
        let chunk = remaining.min(buffer.len() as u64) as usize;
        let size = match input.read(&mut buffer[..chunk]) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            result => result?,
        };
        if size == 0 {
            return Err(Error::BlobLength);
        }
        let bytes = &buffer[..size];
        hash.update(bytes);
        output.write_all(bytes)?;
        remaining -= size as u64;
    }
    match input.read_exact(&mut buffer[..1]) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {}
        Err(error) => return Err(error.into()),
        Ok(()) => return Err(Error::BlobLength),
    }
    if <[u8; 32]>::from(hash.finalize()) != expected.sha256 {
        return Err(Error::BlobDigest);
    }
    Ok(())
}

fn validated_blobs(assets: &BTreeMap<String, Blob>) -> Result<Vec<&Blob>> {
    // An earlier length conflict takes precedence over a later invalid path.
    let mut seen = Vec::with_capacity(assets.len());
    let paths: Result<()> = assets.iter().try_for_each(|(name, blob)| {
        check_asset_path(name)?;
        seen.push(blob);
        Ok(())
    });
    seen.sort_unstable_by(|a, b| a.sha256.cmp(&b.sha256));
    seen.dedup();
    if seen.windows(2).any(|w| w[0].sha256 == w[1].sha256) {
        return Err(Error::ConflictingBlobLength);
    }
    paths?;
    Ok(seen)
}

/// A host whose build lists the features it linked. Its updates carry the list too, and the
/// signer checks that the list describes the plan they bring.
pub struct FeatureHost {
    pub target: &'static str,
    /// Marks a list, and begins each feature in it.
    pub name: &'static str,
    /// Begins the entry with the digest of the plan the list describes.
    pub plan: &'static str,
    /// The asset with that plan.
    pub asset: &'static str,
    /// The assets an update must bring.
    pub files: &'static [HostFile],
    /// Whether a new binary starts with the release it embeds, and not with an update that the
    /// binary before it selected.
    pub starts_embedded: bool,
}

impl FeatureHost {
    fn installed(capabilities: &BTreeSet<String>) -> Option<&'static Self> {
        FEATURE_HOSTS
            .iter()
            .find(|host| capabilities.contains(host.name))
    }

    /// The capabilities that bind a build's list to the files it made from its plan: the digest
    /// of the plan, and the name and digest of each other file. They are never a need.
    pub fn plan_files(&self, assets: &BTreeMap<String, Blob>) -> BTreeSet<String> {
        let names = self.files.iter().map(|file| file.asset);
        let collection = self.name == MAC_HOST && assets.contains_key("origin.plan");
        names
            .chain([self.asset])
            .chain(collection.then_some("origin.plan"))
            .chain(collection.then_some("app.ibc"))
            .filter_map(|name| Some(self.binding(name, assets.get(name)?.sha256)))
            .collect()
    }

    fn binding(&self, name: &str, digest: BlobDigest) -> String {
        let digest = encode_hex(digest);
        if name == self.asset {
            format!("{}{digest}", self.plan)
        } else {
            format!("{}{name}#{digest}", self.plan)
        }
    }
}

/// An asset that a host's updates need for one of its features.
pub struct HostFile {
    pub feature: &'static str,
    pub asset: &'static str,
    /// Whether every update needs it once the installed binary has the feature.
    pub kept: bool,
}

/// The baked shapes that a scene names by their place in its plan. A build with a
/// `delivery.json` always holds the file, empty when its plan draws nothing.
pub const VECTORS: &str = "vectors.bin";
/// An iOS build lists a feature only for a plan that needs it, so an app without one keeps
/// taking updates in a binary that knows no such list. That is why it is no [`FeatureHost`].
pub const IOS_VECTORS: &str = "host.ios.v1.vectors";
/// Begins the name of a widget in an iOS build's list. Its kind and the digest of all that the
/// binary holds of it follow, joined by `#`. An update brings nothing of a widget.
pub const IOS_WIDGET: &str = "host.ios.v1.widget:";
/// The same for a Live Activity.
pub const IOS_ACTIVITY: &str = "host.ios.v1.activity:";
/// Begins the digest of the settings that an iOS build compiles in by route or page number: split
/// widths, sheet stops, sizes and options. A plan with none has no name.
pub const IOS_ROUTES: &str = "host.ios.v1.routes#";
/// The same for a Mac build.
pub const MAC_ROUTES: &str = "host.macos.v1.routes#";
/// Begins the world that an iOS build shows in a `canvas` that names none, `#` and the digest of
/// the names of the others by their place in the plan. An app without worlds has no name.
pub const IOS_WORLDS: &str = "host.ios.v1.worlds:";
/// The same for a Mac build.
pub const MAC_WORLDS: &str = "host.macos.v1.worlds:";
/// The button, unsaved indicator, mutation and app source compiled into Mac close review.
pub const MAC_WORKSPACE_SAVE: &str = "host.macos.v1.workspaceSave#";
/// The digest of compiled app code (`app.rs`, `app.c`, `app.swift`, `app.kt`) and its ABI boundary
/// compiled into the binary (LLP 1172.014 E7). An update cannot replace the compiled library.
pub const IOS_APP_CODE: &str = "host.ios.v1.app-code#";
/// The same for a Mac build.
pub const MAC_APP_CODE: &str = "host.macos.v1.app-code#";
/// The same for an Android build.
pub const ANDROID_APP_CODE: &str = "host.android.v1.app-code#";
/// The same for a Linux build.
pub const LINUX_APP_CODE: &str = "host.linux.v1.app-code#";
/// Bindings and tables compiled into the binary, and what a refusal calls them.
const FIXED_TABLES: &[(&str, &str)] = &[
    #[cfg(feature = "mac-collection")]
    ("Mac collection layout", "host.macos.v1.collection#"),
    ("route settings", IOS_ROUTES),
    ("route settings", MAC_ROUTES),
    ("workspace Save binding", MAC_WORKSPACE_SAVE),
    ("canvas worlds", IOS_WORLDS),
    ("canvas worlds", MAC_WORLDS),
    ("compiled app code", IOS_APP_CODE),
    ("compiled app code", MAC_APP_CODE),
    ("compiled app code", ANDROID_APP_CODE),
    ("compiled app code", LINUX_APP_CODE),
];
pub const IOS_FILES: [HostFile; 1] = [HostFile {
    feature: IOS_VECTORS,
    asset: VECTORS,
    kept: true,
}];
pub const MAC_HOST: &str = "host.macos.v1";
/// The Mac host takes [`VECTORS`] from the release. `host.macos.v1.vectors` names its drawing
/// code, which earlier binaries have too.
pub const MAC_VECTORS: &str = "host.macos.v1.vectors-file";
pub const MAC_ORIGIN: &str = "host.macos.v1.origin";

/// A local collection carries its plan inside the envelope. No second plan can drift from it.
pub fn mac_plan_name(capabilities: &BTreeSet<String>) -> &'static str {
    if capabilities.contains(MAC_ORIGIN) {
        "origin.plan"
    } else {
        "plan.bin"
    }
}

#[cfg(any(
    feature = "mac-collection",
    target_os = "macos",
    target_os = "linux",
    windows
))]
fn check_mac_files(
    installed: &BTreeSet<String>,
    manifest: &BundleManifest,
) -> std::result::Result<(), String> {
    let [host, _] = &FEATURE_HOSTS;
    let assets = &manifest.assets;
    let files = manifest
        .linked_capabilities
        .iter()
        .filter(|name| name.starts_with(host.plan));
    if installed.contains(MAC_ORIGIN) != manifest.linked_capabilities.contains(MAC_ORIGIN)
        || assets.contains_key("origin.plan") == assets.contains_key("plan.bin")
        || !installed.contains(MAC_HOST)
        || !manifest.linked_capabilities.contains(MAC_HOST)
        || !assets.contains_key(mac_plan_name(installed))
        || !assets.contains_key(VECTORS)
        || !files.eq(&host.plan_files(assets))
    {
        return Err(format!(
            "use linked_capabilities, {} and vectors.bin from the same Mac build",
            mac_plan_name(installed)
        ));
    }
    if installed.contains("host.macos.v1.core.ibex_carrier") && !assets.contains_key("app.ibc") {
        return Err("the installed Mac app requires app.ibc".into());
    }
    Ok(())
}

pub fn mac_plan_binding(name: &str, bytes: &[u8]) -> String {
    FEATURE_HOSTS[0].binding(name, sha256_bytes(bytes))
}

pub const MAC_PLAN: &str = "host.macos.v1.plan:";
pub const ANDROID_HOST: &str = "host.android.v1";
pub const ANDROID_PLAN: &str = "host.android.v1.plan:";
pub const ANDROID_COLLECTION: HostFile = HostFile {
    feature: "host.android.v1.collection",
    asset: "app.collection",
    kept: true,
};
pub const FEATURE_HOSTS: [FeatureHost; 2] = [
    FeatureHost {
        target: "macos-arm64",
        name: MAC_HOST,
        plan: MAC_PLAN,
        asset: "plan.bin",
        files: &[HostFile {
            feature: MAC_VECTORS,
            asset: VECTORS,
            kept: true,
        }],
        starts_embedded: false,
    },
    FeatureHost {
        target: "android-arm64",
        name: ANDROID_HOST,
        plan: ANDROID_PLAN,
        asset: "app.plan",
        files: &[
            HostFile {
                feature: ANDROID_HOST,
                asset: "app.plan",
                kept: true,
            },
            // The installed host opens the bytecode whether or not a plan calls it.
            HostFile {
                feature: "host.android.v1.app-sources",
                asset: "app.ibc",
                kept: true,
            },
            HostFile {
                feature: "host.android.v1.vectors",
                asset: VECTORS,
                kept: false,
            },
            #[cfg(any(
                feature = "android-collection",
                not(any(target_os = "android", target_os = "ios"))
            ))]
            ANDROID_COLLECTION,
        ],
        starts_embedded: true,
    },
];

/// The plan files this target can open from a release.
pub fn plan_asset_names(manifest: &BundleManifest) -> impl Iterator<Item = &'static str> + '_ {
    FEATURE_HOSTS
        .iter()
        .filter(|h| h.target == manifest.target)
        .map(|h| {
            if h.name == MAC_HOST {
                mac_plan_name(&manifest.linked_capabilities)
            } else {
                h.asset
            }
        })
        .chain(
            ["hello.plan", "origin.plan"]
                .into_iter()
                .filter(|_| manifest.target == "ios-arm64"),
        )
        .filter(|name| manifest.assets.contains_key(*name))
}

#[cfg(all(feature = "refusals", not(target_arch = "wasm32")))]
pub use store::{Refusal, RefusedReason};

#[cfg(not(target_arch = "wasm32"))]
mod host_read;
