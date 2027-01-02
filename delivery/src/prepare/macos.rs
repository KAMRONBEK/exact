//! The Mac build supplies the exact plan, drawings and optional bytecode it would install.
use super::*;
use crate::{mac_plan_name, MAC_HOST, VECTORS};
use exact_trust::VerifiedOutcome;

pub const MAC_TARGET: &str = "macos-arm64";

pub fn mac_build(path: &Path) -> Result<DeliveryBootstrap> {
    // The root of a shipped build can have run out. A later root still leads on from it.
    let (app, _) = DeliveryBootstrap::parse_for_launch(&input(path)?)?;
    if app.target != MAC_TARGET || !app.linked_capabilities.contains(MAC_HOST) {
        return Err(invalid("use a built macos-arm64 delivery.json with linked_capabilities from Contents/Resources"));
    }
    Ok(app)
}

pub(super) fn check_files(app: &DeliveryBootstrap, manifest: &BundleManifest) -> Result<()> {
    crate::check_mac_files(&app.linked_capabilities, manifest).map_err(invalid)
}

fn picture(name: &str) -> bool {
    name.starts_with("assets/") || name.starts_with("ExactImages/assets/")
}

/// The Mac builder includes only pictures under these paths, even for
/// extensionless names. Direct callers must meet the same condition.
fn check_pictures(installed: &DeliveryBootstrap, manifest: &BundleManifest) -> Result<bool> {
    let Some(name) = manifest.assets.keys().find(|name| picture(name)) else {
        return Ok(false);
    };
    if !installed.linked_capabilities.contains(MAC_PICTURES)
        || !manifest.linked_capabilities.contains(MAC_PICTURES)
    {
        return Err(invalid(format!(
            "The update brings {name}. Ship a Mac build with {MAC_PICTURES}."
        )));
    }
    Ok(true)
}

/// The bundle of an update built in `resources`. `roots` leads on from the root of `installed`.
pub fn mac_manifest(
    installed: &DeliveryBootstrap,
    shipped: &Path,
    resources: &Path,
    roots: &RootList,
) -> Result<BundleManifest> {
    // Only grants and linked features can differ. The envelope checks both as subsets.
    let mut build = mac_build(&resources.join("delivery.json"))?;
    let v = build.schema_version;
    let mut manifest = BundleManifest {
        target: build.target.clone(),
        runtime_abi: build.runtime_abi,
        plan_format: build.plan_format,
        grants: std::mem::replace(&mut build.grants, installed.grants.clone()),
        linked_capabilities: std::mem::replace(
            &mut build.linked_capabilities,
            installed.linked_capabilities.clone(),
        ),
        schema: Schema {
            min_read: v,
            max_read: v,
            writes: v,
        },
        assets: serde_json::from_slice(&input(&resources.join("delivery-assets.json"))?)?,
        plan_requirements: None,
    };
    validated_blobs(&manifest.assets)?;
    if !installed.linked_capabilities.contains(MAC_PICTURES) {
        manifest
            .assets
            .retain(|name, blob| !picture(name) || !bundled_picture(shipped, name, *blob));
    }
    if !check_pictures(installed, &manifest)? {
        manifest.linked_capabilities.remove(MAC_PICTURES);
    }
    if let Err(error) = check_envelope(&manifest, &configuration(installed).envelope) {
        if !matches!(&error, Error::Envelope(reason) if reason.starts_with("capability ")) {
            return Err(error);
        }
        // One change can require several features, such as native hints and tooltips.
        let missing = manifest
            .linked_capabilities
            .difference(&installed.linked_capabilities)
            .filter(|name| !name.starts_with(crate::MAC_PLAN))
            .map(|name| {
                let Some(feature) = name.strip_prefix(MAC_HOST) else {
                    return name.as_str();
                };
                if feature.starts_with(".expression#") || feature.starts_with(".expressions#") {
                    "the expression code required by this update"
                } else {
                    feature.strip_prefix(".kind.").unwrap_or(name)
                }
            })
            .collect::<std::collections::BTreeSet<_>>();
        if !missing.is_empty() {
            return Err(invalid(format!(
                "the installed Mac app lacks {}",
                missing.into_iter().collect::<Vec<_>>().join(", ")
            )));
        }
        return Err(error);
    }
    // A renewal gives the app's source a later root than the shipped build has.
    let held = roots.position(&installed.root_text);
    if held.is_some() && roots.position(&build.root_text) > held {
        build.root_version = installed.root_version;
        build.root_text.clone_from(&installed.root_text);
    }
    if &build != installed {
        return Err(invalid(
            "use the same delivery.json as the shipped Mac build",
        ));
    }
    check_files(installed, &manifest)?;
    for (name, blob) in &manifest.assets {
        if name != mac_plan_name(&installed.linked_capabilities)
            && !matches!(name.as_str(), VECTORS | "app.ibc")
            && !picture(name)
        {
            return Err(invalid(format!("unexpected Mac update asset {name}")));
        }
        verify_blob(open_input(&resources.join(name))?, *blob)?;
    }
    Ok(manifest)
}

/// Read the shipped plan only when its bootstrap binds these bytes.
pub fn mac_embedded_plan(bootstrap: &Path, installed: &DeliveryBootstrap) -> Result<Vec<u8>> {
    let name = mac_plan_name(&installed.linked_capabilities);
    let bytes = fs::read(bootstrap.with_file_name(name))?;
    if !installed
        .linked_capabilities
        .contains(&crate::mac_plan_binding(name, &bytes))
    {
        return Err(invalid(format!(
            "Use {name} and delivery.json from the same shipped Mac build."
        )));
    }
    Ok(bytes)
}

/// Verifies the release in the origin. A build can hold a later root than that release was signed
/// under, and then only `roots` can lead back to it. A renewal can keep the release keys, so
/// several roots can verify it. The oldest counts, because an app can still hold that one.
fn published(
    installed: &TrustState,
    prior: &SignedUpdateMetadata,
    roots: &RootList,
) -> Result<VerifiedOutcome> {
    let now = clock()?;
    let mut refusal = "it names no root, and the list starts after root 1".to_owned();
    // A release without a chain is from before the first renewal.
    if !prior.root_chain.is_empty() || roots.roots()[0].1.version == 1 {
        for (text, root) in roots.roots() {
            let state = TrustState {
                root_version: root.version,
                root_bytes: text.clone().into_bytes(),
                ..installed.clone()
            };
            match historical(&state, prior, now) {
                Err(Error::Trust(error)) => refusal = error.to_string(),
                verified => return verified,
            }
        }
    }
    Err(invalid(format!("no known root of this app verifies the published update.json: {refusal}. If the root was renewed, name the folder with the newest roots.json in --keys. If that list no longer reaches back to this release, ship a new binary with an origin of its own")))
}

/// Whether an app with one of `roots` can have taken this release. A stolen key can sign a
/// sequence that its root does not open, and a renewal that keeps the key can open it later.
fn can_be_taken(
    installed: &DeliveryBootstrap,
    prior: &SignedUpdateMetadata,
    roots: &RootList,
) -> Result<bool> {
    let issued = issued_at(prior)?;
    let policy = VerifierPolicy::app(installed.targets_seq_floor);
    Ok(roots.roots().iter().any(|(text, root)| {
        let state = TrustState {
            root_version: root.version,
            root_bytes: text.clone().into_bytes(),
            targets_seq_floor: 0,
            ..configuration(installed).bootstrap.into_trust_state()
        };
        // An app holds the root from its date on.
        authenticate(&state, prior, issued.max(root.issued_at), policy).is_ok()
    }))
}

/// What a check and a publication refuse alike: saved states that the candidate cannot read, and
/// a chain in `roots` that an installed app cannot follow.
pub fn mac_saved_states(
    origin: &Path,
    installed: &DeliveryBootstrap,
    shipped: &[u8],
    candidate: (&BundleManifest, &[u8]),
    needs: PlanNeeds,
    roots: &RootList,
) -> Result<(String, Option<u64>)> {
    let (compared, prior) = saved_states(origin, installed, shipped, candidate, needs, roots)?;
    Ok((compared, prior.map(|(sequence, _)| sequence)))
}

/// Also returns the sequence and the newest root of the published release. The sequence is 0 if no
/// app can have taken that release.
fn saved_states(
    origin: &Path,
    installed: &DeliveryBootstrap,
    shipped: &[u8],
    candidate: (&BundleManifest, &[u8]),
    needs: PlanNeeds,
    roots: &RootList,
) -> Result<(String, Option<(u64, String)>)> {
    check_pictures(installed, candidate.0)?;
    (needs.installed)(
        candidate.0,
        (shipped, false),
        ("plan.bin", candidate.1),
        None,
        None,
        &|_| Err("Mac picture files must be listed by the build.".into()),
    )
    .map_err(invalid)?;
    let mut newest = None;
    let mut published_release = None;
    let mut sequence = 0;
    let mut status = None;
    if let Some(head) = record::open(&origin.join("update.json"))? {
        let prior: SignedUpdateMetadata =
            serde_json::from_slice(&bounded(head, METADATA_JSON_LIMIT)?)?;
        let config = configuration(installed);
        let state = config.bootstrap.into_trust_state();
        let verified = published_release.insert(published(&state, &prior, roots)?);
        if can_be_taken(installed, &prior, roots)? {
            sequence = verified.targets.sequence;
        }
        match verify_head(verified, prior.manifest.as_bytes(), &config.envelope) {
            Ok((_, manifest)) => {
                if check_files(installed, &manifest).is_err() {
                    status = Some("; newest release not compared (installed binary cannot run it)");
                } else {
                    let blobs = Directory::open(&origin.join("blobs"))?;
                    let plan = asset(
                        &blobs,
                        &manifest,
                        mac_plan_name(&installed.linked_capabilities),
                    )?;
                    if (needs.persisted)(&plan, candidate.1, None).map_err(invalid)? {
                        newest = Some(plan);
                        status = Some(" and newest release");
                    } else {
                        status = Some("; newest release not compared (plan cannot be read)");
                    }
                }
            }
            Err(Error::Envelope(_)) => {
                status = Some("; newest release not compared (installed binary cannot run it)");
            }
            Err(error) => return Err(error),
        }
    }
    let checked = (needs.persisted)(shipped, candidate.1, newest.as_deref()).map_err(invalid)?;
    let mut compared = if checked {
        "shipped build"
    } else {
        "shipped build not compared (plan cannot be read)"
    }
    .to_owned();
    compared.push_str(status.unwrap_or(""));
    roots.check_reaches(&installed.root_text)?;
    let prior = match published_release {
        Some(prior) => {
            // An app can hold the newest root of that release.
            let held = held_root(&prior)?;
            roots.check_reaches(&held)?;
            Some((sequence, held))
        }
        None => None,
    };
    Ok((compared, prior))
}

/// Serialize writers across sequence reservation and replacement of the head. `sign` gets the
/// sequence and the newest root of the published release, and must sign above that sequence, which
/// is 0 if no app can have taken that release. It can read a later list than `roots`, and must
/// refuse one whose chain does not reach that root.
pub fn publish_mac(
    origin: &Path,
    resources: &Path,
    installed: &DeliveryBootstrap,
    shipped: &[u8],
    manifest: &BundleManifest,
    needs: PlanNeeds,
    roots: &RootList,
    sign: impl FnOnce(Option<(u64, &str)>) -> Result<Vec<u8>>,
) -> Result<String> {
    let _lock = record::transaction(origin)?;
    let candidate = fs::read(resources.join(mac_plan_name(&installed.linked_capabilities)))?;
    let candidate = (manifest, &candidate[..]);
    let (compared, prior) = saved_states(origin, installed, shipped, candidate, needs, roots)?;
    let signed = sign(prior.as_ref().map(|(last, held)| (*last, held.as_str())))?;
    let blobs = Directory::open(origin)?.ensure("blobs")?;
    for (name, blob) in &manifest.assets {
        let hash = encode_hex(blob.sha256);
        if let Some(existing) = blobs.open_file(&hash, false)? {
            verify_blob(existing, *blob)?;
        } else {
            let mut file = tempfile::NamedTempFile::new_in(origin.join("blobs"))?;
            transfer_blob(open_input(&resources.join(name))?, *blob, &mut file)?;
            file.as_file().sync_all()?;
            file.persist_noclobber(origin.join("blobs").join(hash))
                .map_err(|e| e.error)?;
        }
    }
    blobs.sync()?;
    record::write_bytes(&origin.join("update.json"), &signed)?;
    Ok(compared)
}
