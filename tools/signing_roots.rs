//! The public roots of one update stream, and their renewal (LLP 1193 D1).
//!
//! An installed app follows a new root only from the root it holds, so a second root with the
//! same version would shut it out for good. The record therefore lists them, and a renewal
//! refuses whenever a later root may exist that the record lacks.
//!
//! Messages here name files without the folder that holds the keys.
use super::*;
use exact_delivery::{host::METADATA_JSON_LIMIT, prepare::RootList};
use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::path::PathBuf;

const RECORD: &str = "roots.json";
const DAY: u64 = 86_400;
const WARN_SECS: u64 = 30 * DAY;

/// The roots of a stream as `roots.json` keeps them.
pub(crate) struct Roots(RootList);

impl Roots {
    pub(crate) fn first(root: String) -> Result<Self> {
        Ok(Self(RootList::first(root)?))
    }

    /// Whether signatures lead from `root` to `next`: in one step, or through the record in `keys`.
    #[allow(dead_code)] // The example signer does not use it.
    pub(crate) fn follows(keys: Option<&Path>, root: &str, next: &str) -> bool {
        let listed = keys
            .and_then(|keys| Self::read(keys).ok()?)
            .is_some_and(|roots| {
                let held = roots.0.position(root);
                held.is_some() && roots.0.position(next) > held
            });
        listed || Self::first(root.into()).is_ok_and(|mut roots| roots.0.push(next.into()).is_ok())
    }

    fn read(dir: &Path) -> Result<Option<Self>> {
        let file = match fs::File::open(dir.join(RECORD)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            file => file.map_err(|e| format!("{RECORD}: {e}"))?,
        };
        let parse = || -> Result<Self> {
            let mut bytes = Vec::new();
            file.take(METADATA_JSON_LIMIT as u64 + 1)
                .read_to_end(&mut bytes)?;
            if bytes.len() > METADATA_JSON_LIMIT {
                return Err("the file is too large".into());
            }
            let mut texts = serde_json::from_slice::<Vec<String>>(&bytes)?.into_iter();
            let mut roots = RootList::first(texts.next().ok_or("the list is empty")?)?;
            texts.try_for_each(|root| roots.push(root))?;
            Ok(Self(roots))
        };
        parse()
            .map(Some)
            .map_err(|e| format!("{RECORD}: {e}").into())
    }

    fn bytes(&self) -> Result<Vec<u8>> {
        let texts: Vec<_> = self.0.roots().iter().map(|(text, _)| text).collect();
        Ok(serde_json::to_vec_pretty(&texts)?)
    }

    pub(crate) fn write(&self, dir: &Path) -> Result<()> {
        replace(&dir.join(RECORD), &self.bytes()?)
    }

    /// Makes the record small enough to be read again. Forgets only roots that have run out and
    /// that no release can lead on from. Returns the version of the last one forgotten.
    fn fit(&mut self, limit: usize, now: u64) -> Result<Option<u64>> {
        let mut forgotten = None;
        while self.bytes()?.len() > limit {
            let (_, oldest) = &self.0.roots()[0];
            if self.0.start() < 2 {
                return Err(format!("{RECORD} would grow over {limit} bytes, and releases still lead on from root {}, the oldest in it. Make new keys with `exact keys` and ship a new binary with an origin of its own", oldest.version).into());
            }
            if now < oldest.expires_at {
                return Err(format!("{RECORD} would grow over {limit} bytes, and root {}, the oldest in it, has not run out. Renew again after that", oldest.version).into());
            }
            forgotten = Some(oldest.version);
            self.0.forget(1);
        }
        Ok(forgotten)
    }

    pub(crate) fn newest(&self) -> &RootMetadata {
        &self.0.newest().1
    }

    pub(crate) fn list(&self) -> &RootList {
        &self.0
    }

    /// The record in `dir`, unless a key file there shows that it is out of date.
    pub(crate) fn of(dir: &Path, app: &DeliveryBootstrap) -> Result<Self> {
        let roots = Self::listed(dir, app)?;
        roots.check_keys(dir)?;
        Ok(roots)
    }

    /// The record in `dir`, which must hold the root of `app`. Keys made before the record
    /// existed have none, and then only a first root can be known to be the newest. Looks at no
    /// other file in `dir`.
    pub(crate) fn listed(dir: &Path, app: &DeliveryBootstrap) -> Result<Self> {
        match Self::read(dir)? {
            None if app.root_version == 1 => Self::first(app.root_text.clone()),
            None => Err(format!("{RECORD} is missing from the keys folder, and delivery.json has root {}. Copy the file from the folder where the root was renewed", app.root_version).into()),
            Some(roots) => roots.holding(app),
        }
    }

    /// Refuses a key file of a later root than the newest one. It shows a renewal that the record
    /// does not have.
    fn check_keys(&self, dir: &Path) -> Result<()> {
        let newest = self.newest().version;
        let later = key_files(dir)?.into_iter().filter_map(|path| {
            let name = path.file_name()?.to_str()?;
            let versions = ["root", "targets", "timestamp"].map(|stem| key_version(name, stem));
            Some((versions.into_iter().flatten().max()?, name.to_owned()))
        });
        match later.max() {
            Some((version, name)) if version > newest => {
                let unfinished = if version - newest == 1 {
                    " If that renewal never finished, move the key file away and try again."
                } else {
                    ""
                };
                Err(format!("{name} exists, but the newest root known here is root {newest}. Copy the newest {RECORD} here, from its backup or from the folder where the root was renewed.{unfinished}").into())
            }
            _ => Ok(()),
        }
    }

    fn holding(self, app: &DeliveryBootstrap) -> Result<Self> {
        let version = app.root_version;
        let newest = self.newest().version;
        if self.0.position(&app.root_text).is_some() {
            Ok(self)
        } else if newest.saturating_sub(version) > MAX_ROOT_STEPS as u64 {
            Err(format!("this delivery.json has root {version}, and {RECORD} ends at root {newest}. An installed app follows no more than {MAX_ROOT_STEPS} renewals. Ship a new binary with the newest delivery.json").into())
        } else {
            Err(format!("{RECORD} lacks root {version} of this delivery.json. It ends at root {newest}. Use the keys of this app and the newest {RECORD}").into())
        }
    }

    /// The roots that lead on from `shipped` to the delivery.json in the app's source. Without
    /// the keys folder, only the root right after the shipped one shows by itself that it follows.
    #[allow(dead_code)] // The example signer does not use it.
    pub(crate) fn between(
        keys: Option<&Path>,
        shipped: &DeliveryBootstrap,
        source: &DeliveryBootstrap,
    ) -> Result<Self> {
        if let Some(keys) = keys {
            return Self::listed(keys, source)?.holding(shipped);
        }
        let mut roots = Self::first(shipped.root_text.clone())?;
        if source.root_version > shipped.root_version {
            roots.0.push(source.root_text.clone()).map_err(|e| {
                format!("the app's delivery.json has root {}, and nothing shows that it follows root {} of the shipped build: {e}. Name the folder with {RECORD} in --keys, or restore the delivery.json of this app", source.root_version, shipped.root_version)
            })?;
        }
        Ok(roots)
    }

    /// The sequences that the next release for `app` can have when `last` is the highest so far.
    /// A root that replaced the release keys starts its own range, above what the old keys signed.
    pub(crate) fn open(&self, app: &DeliveryBootstrap, last: u64) -> Result<Range<u64>> {
        let version = self.newest().version;
        let floor = app.targets_seq_floor;
        let top = last_range(version, floor);
        let end = range_start(top.saturating_add(1)).unwrap_or(u64::MAX);
        let end = end.min(MAX_SEQUENCE + 1);
        let keys = |root: &RootMetadata| {
            root.targets
                .keys
                .iter()
                .map(|key| key.public_key)
                .collect::<BTreeSet<_>>()
        };
        let replaced = self
            .0
            .roots()
            .windows(2)
            .rev()
            .find(|pair| keys(&pair[0].1) != keys(&pair[1].1));
        let first = replaced.map_or(1, |pair| range_start(pair[1].1.version).unwrap_or(u64::MAX));
        let start = first.max(last.max(floor).saturating_add(1));
        if start < end {
            return Ok(start..end);
        }
        Err(if start > MAX_SEQUENCE {
            format!("the range of root {version} ends at sequence {MAX_SEQUENCE} at the latest. The web and the prepared updates for Linux take none above it, so no renewal opens more. Ship a new binary with a `channel` or `domain` of its own, and sign for it with new keys from `exact keys`")
        } else if sequence_range(last) > top {
            format!("the last release has sequence {last}, and an app under root {version} takes none from {end}, unless its binary says that the stream has such numbers. Put \"targets_seq_floor\": {last} into the delivery.json of the app and ship a new binary with it, then sign with that file. For binaries that are older, sign with a copy of their delivery.json that has the same line")
        } else {
            format!("the sequences below {end} are used up, and root {version} opens no more. Renew the root with `exact keys renew`. If its version is then still below {}, ship a new binary with \"targets_seq_floor\": {end} in delivery.json instead", top.saturating_add(1))
        }
        .into())
    }

    /// The published chain, and the part of it that an app with the root of `app` still needs.
    pub(crate) fn chain(&self, app: &DeliveryBootstrap) -> Result<(Vec<String>, Vec<&[u8]>)> {
        self.0.check_reaches(&app.root_text)?;
        let held = self.0.position(&app.root_text).ok_or("unknown root")?;
        let steps = self.0.roots()[held + 1..].iter();
        Ok((
            self.0.published().cloned().collect(),
            steps.map(|(text, _)| text.as_bytes()).collect(),
        ))
    }
}

/// Time left on a root within the 30-day warning period.
pub(crate) fn expiry(root: &RootMetadata, now: u64) -> Option<String> {
    let left = root.expires_at.saturating_sub(now);
    Some(match left / DAY {
        _ if left >= WARN_SECS => return None,
        _ if left == 0 => "has run out".into(),
        0 => "runs out in less than a day".into(),
        1 => "runs out in 1 day".into(),
        days => format!("runs out in {days} days"),
    })
}

pub(crate) fn notice(root: &RootMetadata, now: u64, file: &str) -> Option<String> {
    let when = expiry(root, now)?;
    Some(format!("Root {} {when}. Renew it with `exact keys renew {file} --keys <folder with the root key>`, then replace {file} in the app with the file from the keys folder and publish a release.", root.version))
}

/// Refuses a root that an installed app would refuse now.
pub(crate) fn check_current(roots: &Roots, now: u64) -> Result<()> {
    let (text, root) = roots.0.newest();
    if now >= root.expires_at {
        let notice = notice(root, now, "delivery.json").unwrap();
        return Err(format!("{notice} If it was renewed elsewhere, copy the files that `exact keys renew` listed there into this keys folder instead.").into());
    }
    verify_root_self_signature(
        text.as_bytes(),
        (now > 0).then_some(now),
        &RingEd25519Verifier,
        Default::default(),
    )?;
    Ok(())
}

fn key_files(dir: &Path) -> Result<Vec<PathBuf>> {
    let list = || -> std::io::Result<Vec<PathBuf>> {
        let paths = fs::read_dir(dir)?.map(|entry| Ok(entry?.path()));
        paths
            .filter(|path| path.as_ref().map_or(true, |path| path.is_file()))
            .collect()
    };
    Ok(list().map_err(|e| format!("the keys folder: {e}"))?)
}

/// The root that a key file was made with: `<stem>.pk8` with the first, `<stem>.<version>.pk8`
/// with a later one.
fn key_version(name: &str, stem: &str) -> Option<u64> {
    let number = name.strip_prefix(stem)?.strip_suffix(".pk8")?;
    if number.is_empty() {
        return Some(1);
    }
    let version = number.strip_prefix('.')?.parse().ok()?;
    (number == format!(".{version}")).then_some(version)
}

/// The key files of a role among `<stem>.pk8` and `<stem>.<root version>.pk8` in `dir`. The root
/// names the keys, so a folder can hold those before and after a change. The text says which
/// files cannot be used.
fn named_keys(
    dir: &Path,
    stem: &str,
    role: &RoleKeys,
) -> Result<(Vec<(PathBuf, Ed25519KeyPair)>, String)> {
    let mut found = Vec::new();
    let mut unread = String::new();
    for path in key_files(dir)? {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if key_version(&name, stem).is_none() {
            continue;
        }
        match fs::read(&path)
            .map_err(Into::into)
            .and_then(|bytes| decode_key(&bytes))
        {
            Ok(key) => {
                let id = public(&key).key_id;
                if role.keys.iter().any(|k| k.key_id == id) {
                    found.push((path, key));
                }
            }
            // It can be a key that the newest root no longer names.
            Err(e) => unread.push_str(&format!(" {name} cannot be used: {e}.")),
        }
    }
    Ok((found, unread))
}

/// The keys of a role in `dir`, each once.
pub(super) fn role_keys(dir: &Path, stem: &str, role: &RoleKeys) -> Result<Vec<Ed25519KeyPair>> {
    let (found, unread) = named_keys(dir, stem, role)?;
    let found: BTreeMap<_, _> = found
        .into_iter()
        .map(|(_, key)| (public(&key).key_id, key))
        .collect();
    if found.len() < usize::from(role.threshold) {
        return Err(format!("the keys folder lacks a {stem} key that the newest root names. Copy the {stem} key file made with that root there.{unread}").into());
    }
    Ok(found.into_values().collect())
}

/// Removes what only a build writes, so that the app builds again with the result.
fn as_source(app: &mut DeliveryBootstrap) -> Result<()> {
    if app.target.starts_with("linux") {
        // The build replaces `target` too, and the file no longer shows what the source had.
        if app.embedded_bundle_id.is_some() {
            return Err("this delivery.json was written by a Linux build. Use the one in the app's source, or the newest one beside the root key".into());
        }
        return Ok(());
    }
    app.linked_capabilities
        .retain(|name| !name.starts_with("host.") && !name.starts_with("exact.module.v1."));
    if app.target.starts_with("android") {
        app.embedded_bundle_id = None;
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct Change {
    pub signed_head: bool,
    pub root_key: bool,
    pub release_keys: bool,
}

#[allow(dead_code)] // The example signer reports nothing.
pub(crate) struct Renewal {
    pub version: u64,
    /// What the signing machine needs, without its sequence file and the first release keys.
    /// Relative to the keys folder.
    pub release_files: Vec<PathBuf>,
    /// The first sequence that the replaced release keys cannot sign for an app, and whether
    /// this root opens it. If not, only a new binary with that `targets_seq_floor` does. None if
    /// the keys stay, if no sequence is left, or if the sequence file is not above the floor of the
    /// bootstrap, so that nothing shows what the old keys signed.
    pub above_old_keys: Option<(u64, bool)>,
    /// The oldest root that a release can still lead to the newest one, when that is not the first.
    pub oldest: Option<u64>,
    /// The record lost its roots up to this one, to stay within the size that can be read.
    pub forgotten: Option<u64>,
}

/// Writes the next root of the stream that `bootstrap` belongs to. It needs files alone, so it
/// runs on the machine that keeps the root key.
pub(crate) fn renew(dir: &Path, bootstrap: &Path, change: Change, now: u64) -> Result<Renewal> {
    renew_with(dir, bootstrap, change, now, replace)
}

/// `hand_out` writes the delivery.json, which is the last file.
fn renew_with(
    dir: &Path,
    bootstrap: &Path,
    change: Change,
    now: u64,
    hand_out: impl FnOnce(&Path, &[u8]) -> Result<()>,
) -> Result<Renewal> {
    let (mut app, _) = DeliveryBootstrap::parse_for_launch(&fs::read(bootstrap)?)?;
    as_source(&mut app)?;
    let release = dir.join("release");
    if !dir.is_dir() {
        return Err("--keys does not name a folder. Name the one that holds the root key".into());
    }
    // A signer takes only the inner lock. Keep both until the new keys and list agree.
    let _root_lock = lock(dir)?;
    if !release.is_dir() {
        private_dir(&release)?;
    }
    let _release_lock = lock(&release)?;
    let mut roots = match (Roots::read(dir)?, Roots::read(&release)?) {
        (Some(a), Some(b)) => {
            let rank = |list: &Roots| (list.newest().version, list.0.roots().len());
            let (new, old) = if rank(&a) < rank(&b) { (b, a) } else { (a, b) };
            // The newer copy can have forgotten roots that the older one still lists.
            let first = new.0.roots()[0].1.version;
            let mut shared = old
                .0
                .roots()
                .iter()
                .filter(|(_, root)| root.version >= first);
            let mut listed = new.0.roots().iter();
            if old.newest().version < first || !shared.all(|root| listed.next() == Some(root)) {
                return Err(format!("the two {RECORD} files, beside the root key and in release, name different roots. Restore the one that was published").into());
            }
            new
        }
        (Some(roots), None) | (None, Some(roots)) => roots,
        (None, None) => Roots::of(dir, &app)?,
    };
    roots = roots.holding(&app)?;
    let prior = roots.newest().clone();
    let version = prior.version.checked_add(1).ok_or("the newest root has the highest version there is, so no root can follow it. Make new keys with `exact keys` and ship a new binary with an origin of its own")?;
    // The signing machine can have the only copy that counts.
    let signed = fs::read_to_string(release.join("sequence")).ok();
    let signed = signed.and_then(|text| text.parse().ok()).unwrap_or(0);
    let last = app.targets_seq_floor.max(signed);
    let has_signed = signed > app.targets_seq_floor;
    let file = |stem: &str| format!("{stem}.{version}.pk8");
    let root_file = dir.join(file("root"));
    let targets_file = release.join(file("targets"));
    let timestamp_file = release.join(file("timestamp"));
    roots.check_keys(dir)?;
    roots.check_keys(&release)?;
    let output = dir.join("delivery.json");
    if output.try_exists()? {
        let (last, _) = DeliveryBootstrap::parse_for_launch(&fs::read(&output)?)?;
        // A build can change the target. Once the list drops a root, we can no
        // longer use its signature to recognize a build of the same app.
        let forgotten = last.root_version < roots.0.roots()[0].1.version;
        if last.domain != prior.domain
            || last.channel != prior.channel
            || (forgotten && last.target != app.target)
        {
            return Err("the delivery.json beside the root key has a different domain, channel or target. Move it to the keys folder of its app before renewing".into());
        }
        if !forgotten && roots.0.position(&last.root_text).is_none() {
            return Err(format!(
                "the delivery.json beside the root key has root {}, which {RECORD} does not list. The list ends at root {}. Restore the {RECORD} that lists the published root. If this one does, move that delivery.json away",
                last.root_version,
                prior.version
            )
            .into());
        }
    }
    if now.saturating_add(CLOCK_SKEW_SECS) < prior.issued_at {
        return Err(
            "the clock is behind the date of the present root. Set it and try again".into(),
        );
    }

    let mut signers = role_keys(dir, "root", &prior.root)?;
    let mut next = RootMetadata {
        version,
        issued_at: now,
        expires_at: now + MAX_SIGNED_HEAD_AGE,
        ..prior.clone()
    };
    let mut made = Vec::new();
    let mut new_key = |role: &mut RoleKeys, path: &Path| -> Result<Ed25519KeyPair> {
        // One new key must not stand in for several that were required together.
        if role.threshold > 1 {
            return Err("the present root requires several keys for this role".into());
        }
        let (bytes, key) = generate()?;
        *role = single(&key);
        made.push((path.to_owned(), bytes));
        Ok(key)
    };
    if change.root_key {
        signers.push(new_key(&mut next.root, &root_file)?);
    }
    if change.signed_head {
        set_signed_head(&mut next);
    }
    if change.release_keys {
        new_key(&mut next.targets, &targets_file)?;
        if matches!(next.freshness, FreshnessPolicy::Automated { .. }) {
            new_key(&mut next.timestamp, &timestamp_file)?;
        }
    }
    let text = envelope(&signers, &serialize_root(&next));
    roots.0.push(text.clone())?;
    check_current(&roots, now)?;
    let forgotten = roots.fit(METADATA_JSON_LIMIT, now)?;
    app.root_text = text;
    app.root_version = version;
    let bytes = serde_json::to_vec_pretty(&app)?;
    DeliveryBootstrap::parse_for_launch(&bytes)?;

    let mut handed = vec![release.join(RECORD)];
    // A renewal that stopped after the record was written never listed its new keys.
    for (stem, role) in [("targets", &next.targets), ("timestamp", &next.timestamp)] {
        let (keys, _) = named_keys(&release, stem, role)?;
        handed.extend(keys.into_iter().map(|(path, _)| path).filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            key_version(&name, stem) > Some(1)
        }));
    }
    for (path, key) in &made {
        save(path, key.as_ref())?;
        if path.starts_with(&release) {
            handed.push(path.clone());
        }
    }
    let release_files = handed
        .iter()
        .filter_map(|path| path.strip_prefix(dir).ok().map(Path::to_owned))
        .collect();
    // This write decides the renewal. The two after it are copies that the next one repeats.
    roots.write(dir)?;
    roots.write(&release)?;
    hand_out(&output, &bytes)?;
    let first = roots.0.start() - 1;
    Ok(Renewal {
        version,
        release_files,
        above_old_keys: if change.release_keys {
            let range = last_range(version, last.saturating_add(1 << 40));
            let next = (range_start(range).unwrap_or(u64::MAX), range == version);
            (next.0 <= MAX_SEQUENCE && (has_signed || !next.1)).then_some(next)
        } else {
            None
        },
        oldest: (first > 0).then(|| roots.0.roots()[first].1.version),
        forgotten,
    })
}

#[cfg(test)]
#[path = "signing_roots_tests.rs"]
mod tests;
