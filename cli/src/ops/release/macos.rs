//! `exact build macos`: the app bundle, its archive and disk image, and what admission refuses.
use super::*;
use exact_macos::build::{self, BuildError};
use exact_macos::package::Notary;

fn macos_build_refusal(cwd: &Path, failure: exact_macos::build::PresentationFailure) -> Outcome {
    let ctx = admit::AdmissionContext {
        plan: &failure.plan,
        map: &failure.map,
        cwd,
        host: "macos",
    };
    let mut out = Outcome::default();
    let (links, refusals): (Vec<_>, Vec<_>) =
        failure.refusals.into_iter().partition(|r| r.gaps.is_some());
    for mut gaps in links.into_iter().filter_map(|r| r.gaps) {
        admit::prefer_keyframe_refusal(&mut gaps.missing, &mut gaps.sites, &refusals);
        admit::push_admission_missing(
            &ctx,
            &gaps.missing,
            &gaps.sites,
            |key, _, sites| {
                exact_macos::refusal_guidance(&failure.plan, key, sites.into_iter().flatten())
            },
            &mut out.findings,
        );
    }
    for r in refusals {
        let ranges = match r.range {
            Some(range) => vec![range],
            None => admit::refusal_ranges(&ctx, r.key.as_deref(), &r.sites),
        };
        out.findings
            .push(admit::host_finding(r.message, r.key, r.guidance, ranges));
    }
    for finding in &mut out.findings {
        finding.fixes.push(check_source_fix("macos"));
    }
    out
}

pub(in crate::ops) fn build_refusal(
    request: &Request,
    release: bool,
    error: BuildError,
) -> Outcome {
    let refuse = |id, error: BuildError, fix| {
        Outcome::refused(vec![Diagnostic::new(id, error.to_string()).fix(fix)])
    };
    match error {
        BuildError::Signing(reason) => Outcome::refused(vec![Diagnostic::new(
            ids::BUILD_SIGNING_UNAVAILABLE,
            reason,
        )]),
        e @ BuildError::GroupIdentity(_) => {
            let fix = Fix::command(
                "Sign with the App Group team's identity",
                Applicability::PossiblyWrong,
                [
                    "exact",
                    "build",
                    "macos",
                    "--release",
                    "--sign-identity",
                    "<identity>",
                ],
            );
            refuse(ids::BUILD_SIGNING_UNAVAILABLE, e, fix)
        }
        e @ (BuildError::ExternalSigning | BuildError::GroupProfile(_)) => {
            let args = ["exact", "build", "macos", "--unsigned"]
                .into_iter()
                .chain(release.then_some("--release"));
            let fix = Fix::command(
                "Build for external signing",
                Applicability::PossiblyWrong,
                args,
            );
            refuse(ids::BUILD_SIGNING_UNAVAILABLE, e, fix)
        }
        BuildError::EntitlementsConflict(path, reason) => {
            let path = path.strip_prefix(&request.cwd).unwrap_or(&path);
            let error = BuildError::EntitlementsConflict(path.to_owned(), reason);
            let fix = Fix::command(
                "Rebuild after moving the conflicting entries",
                Applicability::None,
                &request.argv,
            );
            refuse(ids::BUILD_ENTITLEMENTS_CONFLICT, error, fix)
        }
        BuildError::Source(findings) => {
            let fix = |d: Diagnostic| d.fix(check_source_fix("macos"));
            Outcome::refused(findings.into_iter().map(fix).collect())
        }
        BuildError::Admission(reason) => contract::module_findings(&request.cwd, "macos")
            .map_or_else(|| source_finding("macos", reason), Outcome::refused),
        BuildError::Presentation(failure) => macos_build_refusal(&request.cwd, *failure),
        BuildError::Tool(e) => {
            if let Some(d) = crate::module_error(&request.cwd, &e, &request.argv) {
                return Outcome::refused(vec![d]);
            }
            let id = if e.starts_with(build::HOST_PACK_ERROR) {
                ids::BUILD_PRODUCER_UNAVAILABLE
            } else {
                ids::CLI_INTERNAL
            };
            Outcome::refused(vec![
                Diagnostic::new(id, e).lost("The macOS build did not complete.")
            ])
        }
    }
}

fn sign_identity(request: &Request) -> Option<&str> {
    let named = request.string("sign-identity").map(str::trim);
    named.filter(|identity| !identity.is_empty())
}

fn credentials(
    request: &Request,
    profile: DistributionProfile,
) -> Result<Option<Notary>, &'static str> {
    let defaults = request.flag("release")
        && profile.as_str() == "direct"
        && sign_identity(request).is_some()
        && !request.flag("unsigned");
    let input = |flag, variable| {
        if let Some(value) = request.string(flag) {
            return Some(value.trim().to_owned());
        }
        defaults
            .then(|| std::env::var(variable).ok())
            .flatten()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty())
    };
    let key = input("notary-key", "EXACT_NOTARY_KEY");
    let id = input("notary-key-id", "EXACT_NOTARY_KEY_ID");
    let issuer = input("notary-issuer", "EXACT_NOTARY_ISSUER");
    let mut notary = match (request.string("notary-profile").map(str::trim), key, id, issuer) {
        (None, None, None, None) => return Ok(None),
        (Some(name), None, None, None) => Notary::Profile(name.into()),
        (None, Some(path), Some(id), issuer) => Notary::Key { path: path.into(), id, issuer },
        _ => return Err("choose either --notary-profile or --notary-key with --notary-key-id and an optional --notary-issuer"),
    };
    notary.validate()?;
    if let Notary::Key { path, .. } = &mut notary {
        *path = request.cwd.join(&*path);
    }
    Ok(Some(notary))
}

fn explicit_notary(request: &Request) -> bool {
    [
        "notary-key",
        "notary-key-id",
        "notary-issuer",
        "notary-profile",
    ]
    .iter()
    .any(|flag| request.string(flag).is_some())
}

/// What the options of a macOS build have wrong by themselves.
pub(super) fn refused_options(request: &Request, profile: DistributionProfile) -> Option<Outcome> {
    let sign_identity = sign_identity(request);
    let notary = credentials(request, profile);
    let packaged = request.flag("dmg") || sign_identity.is_some() || matches!(notary, Ok(Some(_)));
    let store = profile == DistributionProfile::AppStore;
    let installer = request.string("installer-identity").map(str::trim);
    if store && (request.flag("unsigned") || request.flag("dmg") || explicit_notary(request)) {
        return Some(usage(
            "Omit --unsigned, --dmg and notarization options for the Mac App Store.",
        ));
    }
    if (installer.is_some() && !store)
        || matches!(installer, Some("" | "-"))
        || (store && !request.flag("release"))
    {
        return Some(usage(build::STORE_SIGNING));
    }
    let reason = if packaged && !request.flag("release") {
        "packaging and signing require --release on macOS"
    } else if request.flag("allow-unpinned-host-pack")
        || (request.string("host-pack").is_some() && request.flag("export-host-pack"))
    {
        "choose either --export-host-pack or a matching --host-pack for macOS"
    } else if (sign_identity.is_some() && request.flag("unsigned"))
        || (request.string("sign-identity").is_some() && matches!(sign_identity, None | Some("-")))
    {
        "specify a signing identity without --unsigned, or omit --sign-identity for ad hoc signing"
    } else if let Some(reason) = notary
        .as_ref()
        .err()
        .copied()
        .filter(|_| explicit_notary(request))
    {
        reason
    } else if matches!(notary, Ok(Some(_)))
        && (sign_identity.is_none() || profile.as_str() != "direct")
    {
        "notarization requires --profile direct and --sign-identity"
    } else {
        return None;
    };
    Some(Outcome::refused(vec![Diagnostic::new(ids::CLI_ARGUMENT_MALFORMED, reason)
        .lost("No macOS release was published.")
        .expected("exact build macos --release [--dmg] [--sign-identity <identity> [--notary-profile <profile> | --notary-key <path> --notary-key-id <id> [--notary-issuer <uuid>]]]")]))
}

pub(super) fn build_macos(
    request: &Request,
    profile: DistributionProfile,
    release: bool,
    dmg: bool,
    manifest: Option<&contract::Manifest>,
) -> Outcome {
    let plan_only = request.flag("plan");
    let sign_identity = sign_identity(request);
    let installer_identity = request.string("installer-identity").map(str::trim);
    let missing_store_signing = profile == DistributionProfile::AppStore
        && (sign_identity.is_none()
            || installer_identity.is_none()
            || request.strings("provisioning-profile").is_empty());
    if !plan_only && missing_store_signing {
        return usage(build::STORE_SIGNING);
    }
    let options = exact_macos::MacosBuildOptions {
        profile: Some(profile),
        release,
        unsigned: request.flag("unsigned"),
        out_dir: request.string("out").map(|p| request.cwd.join(p)),
        bundle_id_override: request.string("bundle-id").map(str::to_owned),
        version_override: request.string("version").map(str::to_owned),
        build_number_override: request.string("build-number").map(str::to_owned),
        signing_identity: sign_identity.map(str::to_owned),
        provisioning_profiles: request
            .strings("provisioning-profile")
            .iter()
            .map(|file| request.cwd.join(file))
            .collect(),
    };
    let host_pack = request.string("host-pack").map(|dir| request.cwd.join(dir));
    let export_host_pack = request.flag("export-host-pack");
    if plan_only || !cfg!(target_os = "macos") {
        if let Some(refusal) = super::super::check::browser_refusal(request, manifest) {
            return refusal;
        }
    }
    let mode = match plan_host(ReleasePlatform::Macos, None, None) {
        Ok(m) => Some(m),
        Err(_) if plan_only => None,
        Err(e) => return host_unavailable(e),
    };
    let flavor = if release { "release" } else { "development" };
    let installed = std::env::var_os("EXACT_TOOLCHAIN_ROOT").is_some();
    let use_pack = installed || host_pack.is_some() || export_host_pack;
    let builder = if export_host_pack && installed {
        Err("Export a macOS host pack from the source build of this CLI.".into())
    } else if host_pack.is_some() || export_host_pack {
        Ok(host_pack)
    } else {
        installed::builder(request, exact_toolchain::Use::MacosBuild)
            .map(|root| root.map(|dir| dir.join("macos")))
    };
    let mut result = json!({
        "target": "macos",
        "release": release,
        "flavor": flavor,
        "sdk": null,
        "profile": profile.as_str(),
        "build_mode": mode,
        "permits_native_code_ota": profile.permits_native_code_ota(),
        "distributable": false,
        "notarized": false,
        "macos_host_pack": null,
        "privacy_manifest": null,
        "symbol_archive": null,
        "dsym_archive": null,
        "compiler_work": null,
        "dmg": null,
        "dmg_bytes": null,
        "hardened_runtime": sign_identity.is_some(),
        "signed": null,
        "bundle": null,
    });
    if plan_only {
        if let Some(findings) = contract::module_findings(&request.cwd, "macos") {
            return Outcome::refused(findings);
        }
        let mut blockers = builder.err().into_iter().collect::<Vec<_>>();
        let (app, blocked) = (&request.cwd, &mut blockers);
        let instruction =
            match build::record_signing_plan(&mut result, app, &options, use_pack, blocked) {
                Ok(step) => step,
                Err(error) => return build_refusal(request, release, error),
            };
        if missing_store_signing && !options.provisioning_profiles.is_empty() {
            blockers.push(build::STORE_SIGNING.into());
        }
        let state = if blockers.is_empty() {
            "prepared"
        } else {
            "blocked"
        };
        result["state"] = json!(state);
        result["blockers"] = json!(blockers);
        let mut message = format!("build macos ({}, plan): {state}", profile.as_str());
        for detail in blockers.iter().map(String::as_str).chain(instruction) {
            message.push(' ');
            message.push_str(detail);
        }
        return Outcome::new(result, message);
    }
    if !options.unsigned && !cfg!(target_os = "macos") {
        return Outcome::refused(vec![signing_unavailable(current_target().tag())]);
    }
    let host_pack = match builder {
        Ok(pack) => pack,
        Err(message) => {
            return Outcome::refused(vec![Diagnostic::new(
                ids::BUILD_PRODUCER_UNAVAILABLE,
                message,
            )])
        }
    };
    let input = credentials(request, profile);
    let (notary, defaults) = if explicit_notary(request) {
        match input {
            Ok(value) => (value, Ok(None)),
            Err(reason) => return usage(reason),
        }
    } else {
        (None, input)
    };
    let mut artifacts = exact_macos::package::ReleaseOptions {
        dmg,
        notary,
        installer_identity,
        host_pack: host_pack.as_deref(),
        export_host_pack,
        shares_caches: true,
    };
    let (product, packaged) =
        match build::build_with_notary_defaults(&request.cwd, options, &mut artifacts, defaults) {
            Ok(p) => p,
            Err(error) => return build_refusal(request, release, error),
        };
    let summary = artifacts.record(&mut result, &product, packaged.as_ref(), flavor);
    Outcome::new(result, summary)
}
