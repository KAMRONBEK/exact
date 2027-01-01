//! The public roots of one stream, in order (LLP 1193 D1). Every step is verified when the list
//! is made, so a root in it is a root of the stream and its version number alone proves nothing.
use super::*;
use exact_trust::{parse_root, verify_embedded_root, verify_root_chain, MAX_ROOT_STEPS};

pub struct RootList(Vec<(String, RootMetadata)>);

impl RootList {
    /// Starts at a root that the caller trusts, such as the one in a shipped build.
    pub fn first(root: String) -> Result<Self> {
        let meta = verify_embedded_root(root.as_bytes(), &RingEd25519Verifier, Default::default())
            .map_err(Error::Trust)?;
        Ok(Self(vec![(root, meta)]))
    }

    /// Adds the next root, which the keys of the last one and its own must have signed.
    pub fn push(&mut self, root: String) -> Result<()> {
        let (held, last) = self.0.last().unwrap();
        let (_, next) = parse_root(root.as_bytes()).map_err(Error::Trust)?;
        let state = TrustState {
            domain: last.domain.clone(),
            channel: last.channel.clone(),
            root_version: last.version,
            root_bytes: held.clone().into_bytes(),
            timestamp_seq_floor: 0,
            timestamp_sha256: None,
            timestamp_floor_keys: None,
            targets_seq_floor: 0,
            targets_sha256: [0; 32],
            time_floor: 0,
        };
        // A root in the middle of the list can have run out. Only the newest must be valid now.
        let step = verify_root_chain(
            &state,
            Some(next.issued_at),
            &[root.as_bytes()],
            &RingEd25519Verifier,
            Default::default(),
        );
        step.map_err(|e| {
            invalid(format!(
                "root {} does not follow root {}: {e}",
                next.version, last.version
            ))
        })?;
        self.0.push((root, next));
        Ok(())
    }

    pub fn roots(&self) -> &[(String, RootMetadata)] {
        &self.0
    }

    pub fn newest(&self) -> &(String, RootMetadata) {
        self.0.last().unwrap()
    }

    /// Forgets the first `count` roots. The newest always stays.
    pub fn forget(&mut self, count: usize) {
        self.0.drain(..count.min(self.0.len() - 1));
    }

    /// Where a root is. The whole text identifies it: two roots can have one version.
    pub fn position(&self, root: &str) -> Option<usize> {
        self.0.iter().position(|(text, _)| text == root)
    }

    /// Where a published chain starts. It serves each app that holds one of its roots or the
    /// root before its first, so it names as many as the host accepts (LLP 1172.014 E3).
    pub fn start(&self) -> usize {
        self.0.len().saturating_sub(MAX_ROOT_STEPS).max(1)
    }

    pub fn published(&self) -> impl Iterator<Item = &String> {
        self.0[self.start()..].iter().map(|(text, _)| text)
    }

    /// Refuses unless an app that holds `root` can follow the published chain.
    pub fn check_reaches(&self, root: &str) -> Result<()> {
        let held = self
            .position(root)
            .ok_or_else(|| invalid(format!("the root list does not hold the root that an installed app holds. It ends at root {}. Name the keys folder of this app, with the newest roots.json, in --keys", self.newest().1.version)))?;
        if held + 1 < self.start() {
            return Err(invalid(format!("root {} is more than {MAX_ROOT_STEPS} renewals behind root {}, and an installed app follows no more. Ship a new binary with the newest delivery.json", self.0[held].1.version, self.newest().1.version)));
        }
        Ok(())
    }
}
