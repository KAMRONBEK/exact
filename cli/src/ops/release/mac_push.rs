//! Build a disposable direct release and publish only its update files.
use super::*;
use crate::ops::signing::{expiry_warning, range_warning, signer};
use exact_delivery::prepare::{mac_build, mac_manifest, publish_mac, MAC_TARGET};
use std::fs;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn run(request: &Request) -> signer::Result<Outcome> {
    let mut against = request
        .string("against")
        .map(|path| request.cwd.join(path))
        .ok_or("name the shipped release with --against App.app or its bundled delivery.json")?;
    if request.host.is_none()
        && !contract::Manifest::read(&request.cwd)?.json["host"]["macos"].is_object()
    {
        return Err("name macos after push or configure host.macos in app.json".into());
    }
    if request.flag("stage")
        || request
            .string("profile")
            .is_some_and(|profile| profile != "direct")
        || [
            "bootstrap",
            "recovery",
            "candidate",
            "set",
            "fleet-sha256",
            "ios-build",
        ]
        .iter()
        .any(|name| request.arg(name).is_some())
    {
        return Err(
            "use --against separately from prepared updates and only with the direct profile"
                .into(),
        );
    }
    let publish = match (
        request.flag("check"),
        request.string("keys"),
        request.integer("sequence"),
        request.string("commit"),
        request.string("out"),
    ) {
        (true, _, None, None, _) if !request.flag("publish") => None,
        (false, Some(_), seq, Some(commit), Some(out)) if !out.trim().is_empty() => {
            Some((seq.map(|seq| seq as u64), commit, request.cwd.join(out)))
        }
        _ => {
            return Err(
                "use --check, with --keys if the root was renewed, or supply --keys, --commit and --out to publish"
                    .into(),
            )
        }
    };
    if against.is_dir() {
        against = against.join("Contents/Resources/delivery.json");
    }
    let installed = mac_build(&against).map_err(|e| format!("{}: {e}", against.display()))?;
    if !contract::delivery_file(&request.cwd).is_file()
        || std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some()
    {
        return Err("build the Mac update from a source checkout with the original delivery.json in the app".into());
    }
    contract::shipped_bootstrap(&request.cwd, &fs::read(&against)?).map_err(|e| {
        format!(
            "{} is from another build of the app. {e} Set EXACT_VARIANT to the variant of that release, or unset it for the app itself.",
            against.display()
        )
    })?;
    let keys = request.string("keys").map(|keys| request.cwd.join(keys));
    check_source_root(&contract::delivery_file(&request.cwd), keys.as_deref())?;
    let (_temp, resources) = exact_macos::build::update_candidate(
        &request.cwd,
        &against,
        &installed.linked_capabilities,
    )
    .map_err(|e| e.to_string())?;
    // The source of the app can hold a later root than the shipped build.
    let source = mac_build(&resources.join("delivery.json"))?;
    let roots = signer::roots::Roots::between(keys.as_deref(), &installed, &source)?;
    let shipped = against.parent().ok_or("name the bundled delivery.json")?;
    let manifest = mac_manifest(&installed, shipped, &resources, roots.list())
        .map_err(|e| format!("{e}. Remove the change or ship a new executable."))?;
    let embedded = exact_delivery::prepare::mac_embedded_plan(&against, &installed)?;
    let candidate = fs::read(resources.join(exact_delivery::mac_plan_name(
        &installed.linked_capabilities,
    )))?;
    let origin = request.string("out").map(|out| request.cwd.join(out));
    let (mut saved_states, _) = exact_delivery::prepare::mac_saved_states(
        origin.as_deref().unwrap_or(_temp.path()),
        &installed,
        &embedded,
        (&manifest, &candidate),
        super::push::PLAN_NEEDS,
        roots.list(),
    )?;
    let json = serde_json::to_string(&manifest)?;
    let length = json.len();
    let digest = exact_trust::sha256_hex(json.as_bytes());
    if request.string("expect").is_some_and(|hash| hash != digest) {
        return Err("the manifest changed since --check. Review the new manifest digest".into());
    }
    let mut newest = roots.newest().clone();
    let mut warning = None;
    let sequence = if let (Some((seq, revision, out)), Some(keys)) = (publish, keys) {
        fs::create_dir_all(&out)?;
        let origin = out.canonicalize()?;
        let keys = keys.canonicalize()?;
        if origin.starts_with(&keys) || keys.starts_with(&origin) {
            return Err("keep the release keys separate from the published directory".into());
        }
        let bytes = serde_json::to_vec(&installed)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        let mut sequence = None;
        saved_states = publish_mac(
            &origin,
            &resources,
            &installed,
            &embedded,
            &manifest,
            super::push::PLAN_NEEDS,
            roots.list(),
            |before| {
                let signed = signer::sign_manifest(&keys, &bytes, json, seq, revision, now, before)
                    .map_err(|e| std::io::Error::other(e.to_string()))?;
                // The list can have grown since it was read above.
                newest = exact_trust::parse_root(signed.root.as_bytes())
                    .map_err(exact_delivery::Error::Trust)?
                    .1;
                sequence = Some(signed.sequence);
                warning = range_warning(&signed);
                Ok(signed.update)
            },
        )?;
        sequence
    } else {
        None
    };
    let saved = saved_states;
    let state = if sequence.is_some() {
        "published"
    } else {
        "checked"
    };
    let mut out = Outcome::new(
        json!({
            "state":state, "target":MAC_TARGET, "sequence":sequence, "manifest_sha256":digest,
            "manifest_bytes":length, "bootstrap_provenance":"unverified", "plan_decoding":"pending", "saved_states":saved
        }),
        format!(
            "{state} Mac update {digest}. Plan decoding pending. Saved states compared: {saved}."
        ),
    );
    out.findings.extend(warning);
    out.findings.extend(expiry_warning(&newest));
    Ok(out)
}

/// The app's source carries the root that its next binary ships, so a build does not follow
/// `roots.json` by itself. When that root has run out, say which renewed file belongs there.
fn check_source_root(file: &Path, keys: Option<&Path>) -> signer::Result<()> {
    let Some(keys) = keys else { return Ok(()) };
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let (source, root) = exact_delivery::DeliveryBootstrap::parse_for_launch(&fs::read(file)?)?;
    if now < root.expires_at {
        return Ok(());
    }
    let roots = signer::roots::Roots::listed(keys, &source)?;
    let newest = roots.newest().version;
    if newest > root.version {
        let name = file.file_name().unwrap_or_default().to_string_lossy();
        return Err(format!("root {} in {name} of the app has run out, and roots.json in --keys leads on to root {newest}. `exact keys renew` wrote a delivery.json with that root beside the root key. Copy it over {name} in the app and try again", root.version).into());
    }
    Ok(())
}
