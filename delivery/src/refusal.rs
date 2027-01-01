//! Why the device last refused an update, for an app that reads it (LLP 1172.014 E8).
//!
//! Only a host with the `refusals` feature links this or writes `refused.json`.
use super::*;
use crate::host::SignedUpdateMetadata;
use exact_trust::TrustError;
use serde::{Deserialize, Serialize};

/// The closed list that every host reports.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RefusedReason {
    /// The update service did not answer, or answered without the files.
    Network,
    /// The metadata is not one the installed keys vouch for now.
    Signature,
    /// The release is not newer than what is installed, or the root does not open its sequence.
    Sequence,
    /// The release needs something this binary lacks.
    Incompatible,
    /// A file does not match its digest.
    Content,
    /// The device could not keep the update.
    Storage,
    /// The release started, failed and was rolled back.
    Boot,
}

impl RefusedReason {
    pub const ALL: [Self; 7] = [
        Self::Network,
        Self::Signature,
        Self::Sequence,
        Self::Incompatible,
        Self::Content,
        Self::Storage,
        Self::Boot,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Network => "network",
            Self::Signature => "signature",
            Self::Sequence => "sequence",
            Self::Incompatible => "incompatible",
            Self::Content => "content",
            Self::Storage => "storage",
            Self::Boot => "boot",
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Refusal {
    pub reason: RefusedReason,
    /// The refused release, or 0 if the refusal came before a trusted sequence was read.
    pub sequence: u64,
}

impl Refusal {
    /// Has no default arm, so that a new error does not compile without a reason.
    pub fn new(error: &Error, sequence: u64) -> Self {
        use RefusedReason::*;
        let reason = match error {
            Error::Trust(error) => match error {
                TrustError::TimestampRollback { .. }
                | TrustError::TargetsRollback { .. }
                | TrustError::SequenceRange { .. }
                | TrustError::ImmutableConflict { .. } => Sequence,
                TrustError::Oversized { .. }
                | TrustError::Malformed { .. }
                | TrustError::InvalidPolicy { .. }
                | TrustError::ClockUnavailable
                | TrustError::ClockRollback { .. }
                | TrustError::FutureTimestamp { .. }
                | TrustError::ChainTooLong { .. }
                | TrustError::VersionJump { .. }
                | TrustError::DomainMismatch { .. }
                | TrustError::ChannelMismatch { .. }
                | TrustError::InsufficientSignatures { .. }
                | TrustError::RootExpired { .. }
                | TrustError::TimestampRequired
                | TrustError::TimestampExpired { .. }
                | TrustError::TimestampBindingMismatch { .. }
                | TrustError::TargetsExpired { .. }
                | TrustError::ValidityExceedsPolicy { .. }
                | TrustError::WorkBoundExceeded { .. } => Signature,
            },
            // A signed manifest that this binary cannot read is for a newer one.
            Error::Json(_) if sequence > 0 => Incompatible,
            Error::Json(_) | Error::OversizedMetadata { .. } => Signature,
            Error::Envelope(_) | Error::Schema(_) | Error::Bootstrap(_) => Incompatible,
            Error::ManifestLength
            | Error::ManifestDigest
            | Error::AssetPath(_)
            | Error::ConflictingBlobLength
            | Error::BlobLength
            | Error::BlobDigest
            | Error::UnexpectedBlob
            | Error::MissingBlobs
            | Error::MissingAsset(_) => Content,
            Error::Io(_)
            | Error::SyncDirectory(_)
            | Error::CompatibilityReceipt
            | Error::StaleRelease
            | Error::StaleTrust
            | Error::LaunchRecord
            | Error::StoreOwner
            | Error::MissingTrust => Storage,
            Error::Quarantined
            | Error::LaunchRefused
            | Error::StaleBoot
            | Error::BootStage
            | Error::BootTime
            | Error::BootIdExhausted => Boot,
        };
        Self { reason, sequence }
    }
}

/// A quarantine entry newer than this record is the last refusal, even if
/// the app stopped before it could save the reason separately.
#[derive(Deserialize, Eq, PartialEq, Serialize)]
struct Refused {
    last: Option<Refusal>,
    quarantine: u64,
}

impl Delivery {
    /// Ignore quarantines from earlier builds that kept no refusal record.
    pub(crate) fn begin_refusals(&self, quarantine: u64) {
        if matches!(self.refused_record(), Ok(None)) {
            let record = Refused {
                last: None,
                quarantine,
            };
            // The release is rolled back without the record too.
            let _ = record::write(&self.refused_path(), &record);
        }
    }

    /// The last refusal since an update was selected.
    pub fn refused(&self) -> Result<Option<Refusal>> {
        let Some(record) = self.refused_record()? else {
            return Ok(None);
        };
        let count = self.quarantine_count()?;
        if count == record.quarantine {
            return Ok(record.last);
        }
        let held = self.read_quarantine(count)?;
        Ok(Some(Refusal::new(&held.error(), held.release.sequence)))
    }

    /// Keeps `last` through a restart. A host passes `None` once it has selected an update.
    pub fn set_refused(&self, last: Option<Refusal>) -> Result<()> {
        let record = Refused {
            last,
            quarantine: self.quarantine_count()?,
        };
        // A device without a network does not write at each check.
        if matches!(self.refused_record(), Ok(Some(held)) if held == record) {
            return Ok(());
        }
        record::write(&self.refused_path(), &record)
    }

    /// What `error` says about the signed `metadata` that staging refused.
    pub fn refusal(&self, error: &Error, metadata: &[u8]) -> Refusal {
        let sequence = serde_json::from_slice(metadata)
            .ok()
            .and_then(|metadata| self.refused_sequence(error, &metadata));
        Refusal::new(error, sequence.unwrap_or(0))
    }

    /// A single-document update carries its signed metadata alongside its files.
    pub fn bundle_refusal(&self, error: &Error, bytes: &[u8]) -> Refusal {
        let sequence = if matches!(error, Error::OversizedMetadata { .. }) {
            None
        } else {
            serde_json::from_slice::<crate::host::SignedUpdateBundle>(bytes)
                .ok()
                .and_then(|bundle| {
                    self.refused_sequence(
                        error,
                        &SignedUpdateMetadata {
                            root_chain: bundle.root_chain,
                            timestamp: bundle.timestamp,
                            targets: bundle.targets,
                            manifest: bundle.manifest,
                        },
                    )
                })
        };
        Refusal::new(error, sequence.unwrap_or(0))
    }

    fn refused_sequence(&self, error: &Error, metadata: &SignedUpdateMetadata) -> Option<u64> {
        match error {
            Error::Trust(
                TrustError::TargetsRollback { seq, .. } | TrustError::SequenceRange { seq, .. },
            ) => Some(*seq),
            Error::Trust(
                TrustError::TimestampRollback { seq, .. } | TrustError::ImmutableConflict { seq },
            ) => {
                let trust = self.stored_trust().ok()??;
                let (_, root) = exact_trust::parse_root(&trust.root_bytes).ok()?;
                if let FreshnessPolicy::SignedHead { .. } = root.freshness {
                    return Some(*seq);
                }
                // `seq` can be the timestamp's own. Its signature was verified before either error,
                // and it names the release.
                let timestamp = metadata.timestamp.as_ref()?.as_bytes();
                let (_, timestamp) = exact_trust::parse_timestamp(timestamp).ok()?;
                Some(timestamp.targets_sequence)
            }
            Error::Trust(_) => None,
            _ => {
                let (digest, sequence) = self.verified_targets?;
                (digest == sha256_bytes(metadata.targets.as_bytes())).then_some(sequence)
            }
        }
    }

    fn refused_record(&self) -> Result<Option<Refused>> {
        record::read_bounded(&self.refused_path(), record::QUARANTINE_BYTES)
    }

    fn refused_path(&self) -> PathBuf {
        self.root.join("refused.json")
    }
}
