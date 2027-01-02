//! Single-writer, static release sets (LLP 1265.006 D4).
use super::*;
use crate::{decode_hex, digest_hex::with_hex};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::os::unix::fs::symlink;
use tempfile::TempDir;

pub struct SetReceipt {
    pub comparison: String,
    pub fleet_sha256: String,
    pub changed: usize,
    pub excluded: usize,
    pub unchanged: bool,
    pub saved_states: bool,
    /// The newest root of each changed route.
    pub roots: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Plan {
    fleet: PathBuf,
    changes: Vec<Change>,
    exclude: Vec<String>,
    #[serde(default)]
    shared: Vec<Shared>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shared {
    asset: String,
    sha256: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    route: String,
    candidate: PathBuf,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Member {
    route: String,
    bootstrap: PathBuf,
    recovery: PathBuf,
    bootstrap_sha256: Option<String>,
    recovery_sha256: Option<String>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Index {
    prefix: String,
    routes: BTreeMap<String, Route>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Route {
    scope: (String, String, String),
    bootstrap: String,
    recovery: String,
    heads: Vec<String>,
    approval: String,
    intent: String,
}

fn digest(bytes: &[u8]) -> String {
    encode_hex(sha256_bytes(bytes))
}

fn document(path: &Path) -> Result<Vec<u8>> {
    bounded(open_input(path)?, BUNDLE_JSON_LIMIT)
}

fn current(root: &Path) -> Result<(Index, Option<PathBuf>)> {
    let link = match fs::read_link(root.join("current")) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok((Index::default(), None)),
        other => other?,
    };
    let (dir, hash) = link
        .to_str()
        .and_then(|s| s.split_once('/'))
        .filter(|(dir, hash)| dir.starts_with("release-") && decode_hex(hash).is_some())
        .ok_or_else(|| invalid("invalid origin pointer"))?;
    let bytes = document(&root.join(dir).join("index.json"))?;
    if with_hex(sha256_bytes(&bytes), |h| h != hash) || !root.join(&link).is_dir() {
        return Err(invalid("incomplete origin snapshot"));
    }
    Ok((serde_json::from_slice(&bytes)?, Some(link)))
}

// Sync each file, then issue a full barrier on the completed index before
// switching. A full device flush for every small brand asset dominates a set.
fn sync_object(file: &File) -> Result<()> {
    rustix::fs::fsync(file).map_err(|e| Error::Io(e.into()))
}

fn persist(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = File::create_new(path)?;
    file.write_all(bytes)?;
    sync_object(&file)
}

// Only private scratch files exist until every route has passed and the
// approval matches. Never install hard links to mutable job inputs.
struct Output {
    temp: TempDir,
    blobs: PathBuf,
    archive: PathBuf,
}

impl Output {
    fn new(root: &Path) -> Result<Self> {
        let temp = tempfile::Builder::new()
            .prefix("release-")
            .tempdir_in(root)?;
        let (blobs, archive) = (temp.path().join("blobs"), temp.path().join("archive"));
        fs::create_dir(&blobs)?;
        fs::create_dir(&archive)?;
        Ok(Self {
            temp,
            blobs,
            archive,
        })
    }

    fn stage(
        &self,
        root: &Path,
        src: &Directory,
        manifest: &BundleManifest,
        bytes: &[u8],
    ) -> Result<()> {
        let root_blobs = root.join("blobs");
        for &b in validated_blobs(&manifest.assets)? {
            with_hex(b.sha256, |name| {
                let (dest, file) = (self.blobs.join(name), open(src, name)?);
                if let Some(existing) = record::open(&root_blobs.join(name))? {
                    verify_blob(existing, b)?;
                    verify_blob(file, b)
                } else if dest.try_exists()? {
                    verify_blob(file, b)
                } else {
                    let mut out = File::create_new(dest)?;
                    transfer_blob(file, b, &mut out)?;
                    sync_object(&out)
                }
            })?;
        }
        with_hex(sha256_bytes(bytes), |n| {
            persist(&self.archive.join(n), bytes)
        })
    }

    fn commit(self, root: &Path, index: &Index, at: u64, until: u64) -> Result<()> {
        let bytes = serde_json::to_vec(index)?;
        if bytes.len() > BUNDLE_JSON_LIMIT {
            return Err(invalid("release history exceeds 64 MiB"));
        }
        persist(&self.temp.path().join("index.json"), &bytes)?;
        let index_hash = digest(&bytes);
        let serving = self.temp.path().join(&index_hash);
        fs::create_dir(&serving)?;
        for source in [&self.archive, &self.blobs] {
            let destination = root.join(source.file_name().unwrap());
            fs::create_dir_all(&destination)?;
            for entry in fs::read_dir(source)? {
                let entry = entry?;
                let fname = entry.file_name();
                let path = destination.join(&fname);
                if path.try_exists()? {
                    if source != &self.archive
                        || with_hex(sha256_bytes(&input(&path)?), |h| fname != h)
                    {
                        return Err(invalid("origin object collision"));
                    }
                } else {
                    fs::rename(entry.path(), path)?;
                }
            }
            record::sync_dir(&destination)?;
        }
        let root_archive = root.join("archive");
        for (name, route) in &index.routes {
            let head = route.heads.last().ok_or_else(|| invalid("empty history"))?;
            let linked = serving.join(format!("{name}.json"));
            fs::hard_link(root_archive.join(head), &linked)?;
            if with_hex(sha256_bytes(&input(&linked)?), |h| h != head) {
                return Err(invalid(format!(
                    "route {name}: linked head differs from index"
                )));
            }
        }
        symlink("../../blobs", serving.join("blobs"))?;
        record::sync_dir(&serving)?;
        let link = self.temp.path().join("switch");
        let dir = self
            .temp
            .path()
            .file_name()
            .ok_or_else(|| invalid("missing snapshot name"))?;
        symlink(Path::new(dir).join(index_hash), &link)?;
        record::sync_dir(self.temp.path())?;
        record::sync_dir(root)?;
        File::open(self.temp.path().join("index.json"))?.sync_all()?;
        check_time(at, until, clock()?)?;
        // On an ambiguous failure leave a complete generation for inspection.
        // Dropping the temporary directory after rename would break live reads.
        let _ = self.temp.keep();
        fs::rename(link, root.join("current"))?;
        record::sync_dir(root)
    }
}

fn check_time(at: u64, until: u64, now: u64) -> Result<()> {
    if now < at || now >= until {
        return Err(invalid(
            "clock moved backwards or the set expired during preparation",
        ));
    }
    Ok(())
}

fn relative(file: &Path, path: &Path) -> PathBuf {
    file.parent().unwrap_or(Path::new(".")).join(path)
}

fn valid_name(name: &str) -> bool {
    (1..=96).contains(&name.len())
        && name
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
}

fn membership(plan: &Plan, fleet: Vec<Member>) -> Result<BTreeMap<String, Member>> {
    let mut routes = BTreeMap::new();
    for member in fleet {
        if !valid_name(&member.route) || routes.insert(member.route.clone(), member).is_some() {
            return Err(invalid("invalid or duplicate inventory route"));
        }
    }
    let mut shared = BTreeSet::new();
    if !plan.shared.iter().all(|i| shared.insert(&i.asset)) {
        return Err(invalid("duplicate shared asset"));
    }
    let mut selected = BTreeSet::new();
    for name in plan.changes.iter().map(|c| &c.route).chain(&plan.exclude) {
        if !routes.contains_key(name) || !selected.insert(name) {
            return Err(invalid(format!("unknown or duplicate route {name}")));
        }
    }
    if plan.changes.is_empty() || selected.len() != routes.len() {
        return Err(invalid(
            "supply a change or explicit exclusion for every route and at least one change",
        ));
    }
    Ok(routes)
}

/// Check without writing, or publish only the approved comparison. A caller
/// pinning a fleet requires the complete inventory and pinned enrollment files.
pub fn release_set(
    path: &Path,
    root: &Path,
    fleet_sha256: Option<&str>,
    publish: Option<&str>,
    ios: Option<&dyn PlanCheck>,
    needs: PlanNeeds,
) -> Result<SetReceipt> {
    let raw = document(path)?;
    let plan: Plan = serde_json::from_slice(&raw)?;
    let inventory = relative(path, &plan.fleet);
    let bytes = document(&inventory)?;
    let fleet = digest(&bytes);
    if fleet_sha256.is_some_and(|pin| pin != fleet || !plan.exclude.is_empty()) {
        return Err(invalid(
            "whole-fleet publication requires the pinned inventory and no exclusions",
        ));
    }
    let members = membership(&plan, serde_json::from_slice(&bytes)?)?;
    let lock = || {
        fs::create_dir_all(root)?;
        record::transaction(root)
    };
    let deferred = ios.is_some() && publish.is_some();
    let mut _writer = (publish.is_some() && !deferred).then(lock).transpose()?;
    let (mut index, snapshot) = current(root)?;
    let replay = publish.is_some_and(|e| {
        plan.changes
            .iter()
            .all(|c| index.routes.get(&c.route).is_some_and(|r| r.approval == e))
    });
    let mut output = (_writer.is_some() && !replay)
        .then(|| Output::new(root))
        .transpose()?;
    let mut pending = Vec::new();
    let mut inputs = Vec::with_capacity(plan.changes.len());
    let mut predecessors = Vec::with_capacity(plan.changes.len());
    let now = clock()?;
    let mut roots = Vec::new();
    let mut until = u64::MAX;
    let mut scopes = BTreeSet::new();
    let mut checked = false;
    let saved_states = std::cell::Cell::new(true);
    for change in &plan.changes {
        let name = &change.route;
        let member = &members[name];
        let mut process = || -> Result<()> {
            let bootstrap = input(&relative(&inventory, &member.bootstrap))?;
            let recovery = relative(&inventory, &member.recovery);
            let initial = input(&recovery)?;
            let candidate = relative(path, &change.candidate);
            let bytes = input(&candidate)?;
            let boot_hash = digest(&bootstrap);
            let initial_hash = digest(&initial);
            let head = digest(&bytes);
            if replay {
                inputs.push((boot_hash, initial_hash, head));
                return Ok(());
            }
            for (pin, hash) in [
                (&member.bootstrap_sha256, &boot_hash),
                (&member.recovery_sha256, &initial_hash),
            ] {
                if pin.as_ref().map_or(fleet_sha256.is_some(), |p| p != hash) {
                    return Err(invalid("missing or changed enrollment digest"));
                }
            }
            let (app, _) = DeliveryBootstrap::parse_for_launch(&bootstrap)?;
            let prefix = app
                .origin
                .strip_suffix(".json")
                .and_then(|s| s.strip_suffix(name.as_str()))
                .and_then(|s| s.strip_suffix('/'))
                .filter(|s| s.contains("://"))
                .ok_or_else(|| invalid("bootstrap URL does not match the route"))?;
            if index.prefix.is_empty() {
                index.prefix = prefix.into();
            }
            if index.prefix != prefix {
                return Err(invalid("routes need one common origin directory"));
            }
            if !index.routes.contains_key(name) {
                let scope = (app.domain.clone(), app.channel.clone(), app.target.clone());
                if scopes.is_empty() {
                    scopes.extend(index.routes.values().map(|r| r.scope.clone()));
                }
                if !scopes.insert(scope.clone()) {
                    return Err(invalid("signed stream already bound to another route"));
                }
                let route = Route {
                    scope,
                    bootstrap: boot_hash.clone(),
                    recovery: initial_hash.clone(),
                    ..Default::default()
                };
                index.routes.insert(name.clone(), route);
            }
            let route = index.routes.get_mut(name).unwrap();
            if route.bootstrap != boot_hash || route.recovery != initial_hash {
                return Err(invalid(
                    "bootstrap or initial recovery differs from enrollment",
                ));
            }
            predecessors.push(digest(&serde_json::to_vec(&route.heads)?));
            let v = app.schema_version;
            let config = configuration(&app);
            let state = config.bootstrap.into_trust_state();
            let meta: SignedUpdateMetadata = serde_json::from_slice(&bytes)?;
            let current = admit(&state, &meta, now)?;
            let (id, new) = signed_candidate(
                &current,
                meta.manifest.as_bytes(),
                &app,
                &config.envelope,
                &candidate,
                needs,
            )?;
            for item in &plan.shared {
                let matched = new
                    .assets
                    .get(&item.asset)
                    .is_some_and(|b| with_hex(b.sha256, |h| h == item.sha256));
                if !matched {
                    let asset = &item.asset;
                    return Err(invalid(format!(
                        "signed head omits or differs on shared asset {asset}"
                    )));
                }
            }
            let src = blobs(&candidate)?;
            let new_state = evolution(&src, &new)?;
            let history = route
                .heads
                .last()
                .map(|head| -> Result<_> {
                    let bytes = input(&root.join("archive").join(head))?;
                    if digest(&bytes) != *head {
                        return Err(invalid("published predecessor differs from index"));
                    }
                    let signed: SignedUpdateMetadata = serde_json::from_slice(&bytes)?;
                    let verified = historical(&state, &signed, now)?;
                    let (_, manifest) =
                        verify_head(&verified, signed.manifest.as_bytes(), &config.envelope)?;
                    Ok((Directory::open(&root.join("blobs"))?, manifest))
                })
                .transpose()?;
            let newest = history.as_ref().map(|(dir, manifest)| (dir, manifest));
            let check = |data: &[u8], dir: &Directory, latest| -> Result<()> {
                let prior: SignedUpdateMetadata = serde_json::from_slice(data)?;
                let verified = historical(&state, &prior, now)?;
                let (old_id, old) =
                    verify_head(&verified, prior.manifest.as_bytes(), &config.envelope)?;
                check_advance(old_id, &prior, &verified, id, &meta, now)?;
                content(dir, &old, None)?;
                check_data(v, &old, &new, &evolution(dir, &old)?, &new_state)?;
                let checked = check_saved_states((dir, &old), (&src, &new), latest, needs)?;
                saved_states.set(saved_states.get() && checked);
                Ok(())
            };
            let installed = blobs(&recovery)?;
            check(&initial, &installed, newest)?;
            // An app that keeps its own files keeps those of its embedded release, whatever it
            // runs, so the published heads say nothing about them.
            let first: SignedUpdateMetadata = serde_json::from_slice(&initial)?;
            let first: BundleManifest = serde_json::from_str(&first.manifest)?;
            let build = ios.filter(|_| app.target == "ios-arm64");
            let (saved, _) = check_plan_needs(
                (&installed, &first),
                (&src, &new),
                needs,
                build.map(|build| (build, boot_hash.as_str(), Some(name.as_str()))),
                newest,
            )?;
            saved_states.set(saved_states.get() && saved);
            checked |= build.is_some();
            if !route.heads.is_empty() {
                let root_archive = root.join("archive");
                let root_blobs = Directory::open(&root.join("blobs"))?;
                for past_head in &route.heads {
                    let prior = input(&root_archive.join(past_head))?;
                    if with_hex(sha256_bytes(&prior), |h| h != past_head) {
                        return Err(invalid("published predecessor differs from index"));
                    }
                    check(
                        &prior,
                        &root_blobs,
                        if Some(past_head) == route.heads.last() {
                            None
                        } else {
                            newest
                        },
                    )?;
                }
            }
            if let Some(out) = output.as_ref() {
                out.stage(root, &src, &new, &bytes)?;
            } else if deferred {
                pending.push((name, candidate, new, bytes));
            } else {
                content(&src, &new, None)?;
            }
            roots.push(held_root(&current)?);
            until = until
                .min(current.root.expires_at)
                .min(current.targets.expires_at);
            if let Some(ts) = meta.timestamp {
                let parsed = exact_trust::parse_timestamp(ts.as_bytes()).map_err(Error::Trust)?;
                until = until.min(parsed.1.expires_at);
            }
            route.heads.push(head.clone());
            inputs.push((boot_hash, initial_hash, head));
            Ok(())
        };
        process().map_err(|e| invalid(format!("route {name}: {e}")))?;
    }
    if ios.is_some() && !checked && !replay {
        return Err(invalid("--ios-build requires a changed iOS route"));
    }
    let mut intent = serde_json::to_vec(&(
        "exact-set-v1",
        digest(&raw),
        &fleet,
        fleet_sha256.is_some(),
        inputs,
    ))?;
    if let Some(build) = ios {
        intent.extend(build.record_sha256());
    }
    let intent = digest(&intent);
    let mut comparison = digest(&serde_json::to_vec(&(&intent, predecessors))?);
    if let Some(expected) = publish {
        if replay {
            let changed = |c: &Change| index.routes[&c.route].intent != intent;
            if plan.changes.iter().any(changed) {
                return Err(Error::CompatibilityReceipt);
            }
            comparison = expected.to_owned();
        } else if expected != comparison {
            return Err(Error::CompatibilityReceipt);
        }
    }
    // Delay the first write until every selected head and the approval pass.
    // A concurrent publication invalidates the snapshot we compared.
    if deferred {
        _writer = Some(lock()?);
        if current(root)?.1 != snapshot {
            return Err(Error::CompatibilityReceipt);
        }
        if !replay {
            let out = Output::new(root)?;
            for (name, path, manifest, bytes) in pending {
                blobs(&path)
                    .and_then(|dir| out.stage(root, &dir, &manifest, &bytes))
                    .map_err(|e| invalid(format!("route {name}: {e}")))?;
            }
            output = Some(out);
        }
    }
    if let Some(output) = output {
        for change in &plan.changes {
            let route = index.routes.get_mut(&change.route).unwrap();
            route.approval = comparison.clone();
            route.intent = intent.clone();
        }
        output.commit(root, &index, now, until)?;
    } else if !replay {
        check_time(now, until, clock()?)?;
    }
    Ok(SetReceipt {
        comparison,
        fleet_sha256: fleet,
        changed: plan.changes.len(),
        excluded: plan.exclude.len(),
        unchanged: replay,
        saved_states: !replay && saved_states.get(),
        roots,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn expiry_during_preparation_refuses_the_switch() {
        assert!(super::check_time(5, 10, 9).is_ok());
        assert!(super::check_time(5, 10, 10).is_err());
        assert!(super::check_time(5, 10, 4).is_err());
    }
}
