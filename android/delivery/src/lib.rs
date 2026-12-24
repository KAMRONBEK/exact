//! Signed updates for one Android app process (LLP 1030.006, LLP 1172.014 E1 to E5).
//!
//! An app with `delivery.json` packages this crate as `libexact_delivery.so`, beside the
//! library built for its plan. The Java host may call [`Updates`] from any thread: each call
//! takes the session's lock, except [`Updates::crashed`], which a fault handler can make while
//! another thread stages a file.

mod jni;

use exact_delivery::host::{CrashMarkerSlot, HostSession};
use exact_delivery::{
    decode_hex, ActiveRelease, Blob, DeliveryBootstrap, Error, PriorTermination, ReleaseId, Result,
};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs::{self, File};
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

pub struct Updates {
    state: Mutex<State>,
    marker: CrashMarkerSlot,
    /// The zero of the clock the boot record compares a first frame and a crash with.
    opened: Instant,
    /// The files in the APK, by name. A missing file with one of these digests is copied from
    /// the APK instead of downloaded.
    embedded: BTreeMap<String, Blob>,
}

struct State {
    session: HostSession,
    staged: Option<ReleaseId>,
}

fn unix_secs() -> Option<u64> {
    let time = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
    Some(time.as_secs())
}

impl Updates {
    /// Selects the newest verified release, or the embedded one, and records the launch.
    /// `root` is a directory only this app writes. Each domain and channel has its own store
    /// there, so an APK of another channel can replace this one and take updates.
    pub fn open(
        bootstrap: &[u8],
        embedded: &[u8],
        root: &Path,
        prior: PriorTermination,
    ) -> Result<Self> {
        // An APK's files have no path of their own. The session gets an empty folder in place of
        // the embedded bundle, and the Java host reads the embedded release from the APK.
        let apk = root.join("apk");
        fs::create_dir_all(&apk)?;
        let stream: DeliveryBootstrap = serde_json::from_slice(bootstrap)?;
        let stream = serde_json::to_vec(&(&stream.domain, &stream.channel))?;
        let session = HostSession::launch_bootstrap_assets_json(
            bootstrap,
            root.join(exact_delivery::encode_hex(exact_trust::sha256_bytes(
                &stream,
            ))),
            apk,
            embedded,
            prior,
        )?;
        Ok(Self {
            marker: session.crash_marker_slot(),
            state: Mutex::new(State {
                session,
                staged: None,
            }),
            opened: Instant::now(),
            embedded: serde_json::from_slice(embedded)?,
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn now_ms(&self) -> u64 {
        self.opened.elapsed().as_millis() as u64
    }

    /// Names this launch in what the next one reports about its end, or 0 when the embedded
    /// release runs, which no crash can drop.
    pub fn boot(&self) -> u64 {
        self.state().session.boot_id().map_or(0, u64::from)
    }

    /// The verified files of the release that runs, all from the same one, or `None` when the
    /// embedded release runs. A name the release does not have gets `None` in its place.
    pub fn files(&self, names: &[String]) -> Result<Option<Vec<Option<Vec<u8>>>>> {
        let state = self.state();
        if state.session.active_release() == ActiveRelease::Embedded {
            return Ok(None);
        }
        let read = |name: &String| match state.session.open_asset(name) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(Error::MissingAsset(_)) => Ok(None),
            Err(error) => Err(error),
        };
        names.iter().map(read).collect::<Result<_>>().map(Some)
    }

    /// Drops the release that could not open a session, and selects the one before it.
    pub fn refuse(&self) -> Result<()> {
        self.state().session.reject_launch().map(drop)
    }

    pub fn shown(&self) -> Result<()> {
        self.state().session.mark_first_pixel(self.now_ms())
    }

    pub fn healthy(&self) -> Result<()> {
        self.state().session.mark_healthy(self.now_ms())
    }

    /// Records a crash for the next launch without waiting for another thread.
    pub fn crashed(&self) -> bool {
        self.marker.mark(self.now_ms())
    }

    /// Verifies signed metadata and lists the files the store still needs, one per line: the
    /// digest, the length, and the name of the same file in the APK if there is one.
    pub fn stage(&self, metadata: &[u8]) -> Result<String> {
        let mut state = self.state();
        state.staged = None;
        let now = unix_secs().unwrap_or(0);
        let (id, missing) = state.session.stage_metadata_json(metadata, now)?;
        state.staged = Some(id);
        let mut lines = String::new();
        for blob in missing {
            let digest = exact_delivery::encode_hex(blob.sha256);
            let _ = write!(lines, "{digest} {}", blob.bytes);
            if let Some((name, _)) = self.embedded.iter().find(|(_, own)| **own == blob) {
                let _ = write!(lines, " {name}");
            }
            lines.push('\n');
        }
        Ok(lines)
    }

    /// Verifies one listed file and moves it into the store.
    pub fn blob(&self, digest: &str, file: &Path) -> Result<()> {
        let digest = decode_hex(digest).ok_or(Error::BlobDigest)?;
        let mut state = self.state();
        let id = state.staged.ok_or(Error::StaleRelease)?;
        state
            .session
            .stage_blob_reader(id, digest, File::open(file)?)
    }

    /// Selects the staged release for the next launch, once all its files are in the store.
    pub fn activate(&self) -> Result<()> {
        let mut state = self.state();
        let id = state.staged.take().ok_or(Error::StaleRelease)?;
        state.session.activate(id, unix_secs)
    }

    /// The release that runs, as JSON.
    pub fn status(&self) -> String {
        self.state().session.status_json()
    }
}
