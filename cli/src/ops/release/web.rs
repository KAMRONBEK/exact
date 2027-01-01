use super::*;

pub(super) fn publish_web(
    options: &exact_static_web::Build,
    toolchain: &str,
    public: Option<&[String]>,
) -> exact_op::Envelope {
    let recording = exact_static_web::build_record::Recording {
        toolchain,
        previous: None,
        app_source_maps: false,
        surfaces: Some(crate::web_surfaces::compile),
    };
    // Compressing every file is slow, so only the largest page is measured.
    let mut envelope = if let Some(names) = public {
        let sources: Vec<_> = names.iter().map(String::as_str).collect();
        exact_static_web::request::build_public(options, Some(&recording), &sources)
    } else {
        exact_static_web::build_recorded_with_measure(
            options,
            Some(&recording),
            exact_static_web::Measure::RawOnly,
        )
    };
    exact_static_web::report_largest_page(&mut envelope, &options.out);
    envelope
}

pub(super) fn build_web(request: &Request, profile: DistributionProfile, release: bool) -> Outcome {
    let platform = ReleasePlatform::Web;
    let mode = match plan_host_target(current_target(), platform, HostEnvironment::default()) {
        Ok(mode) => mode,
        Err(e) => return host_unavailable(e),
    };
    let flavor = if release { "release" } else { "development" };
    let mut result = json!({
        "target": "web",
        "release": release,
        "flavor": flavor,
        "sdk": null,
        "profile": profile.as_str(),
        "build_mode": mode,
        "permits_native_code_ota": profile.permits_native_code_ota(),
        "privacy_manifest": null,
        "symbol_archive": null,
        "bundle": null,
    });
    let profile = profile.as_str();
    let options = exact_static_web::Build {
        app: request.cwd.clone(),
        out: output(request, "web"),
        development: !release,
        fragment: None,
    };
    if request.flag("plan") {
        let findings = exact_static_web::check_options(&options);
        if Verdict::of(&findings, request.flag("strict")) != Verdict::Pass {
            return Outcome::refused(findings);
        }
        let mut outcome = Outcome::new(result, format!("build web ({profile}, plan): ok"));
        outcome.findings = findings;
        return outcome;
    }
    let revision = match crate::build_why::revision() {
        Ok(r) => r,
        Err(message) => {
            return Outcome::refused(vec![
                Diagnostic::new(ids::CLI_INTERNAL, message).lost("No web site was published.")
            ]);
        }
    };
    let public = request
        .flag("request-server")
        .then(|| request.strings("public-source"));
    let envelope = publish_web(&options, &revision, public);
    if envelope.verdict != Verdict::Pass {
        return Outcome::refused(envelope.findings);
    }
    result["bundle"] = json!(options.out.display().to_string());
    // A server needs the policies, statuses and workers beside the artifacts.
    for key in [
        "request_server",
        "route_loading",
        "largest_page",
        "statuses",
        "regions",
        "head_policies",
        "permissions_policy",
        "reader_policies",
        "web_previews",
        "preview_policies",
        "reader_worker",
        "reader_wasm",
        "local_workers",
    ] {
        if let Some(value) = envelope.result.get(key) {
            result[key] = value.clone();
        }
    }
    let mut outcome = Outcome::new(
        result,
        format!("build web ({profile}, {flavor}): {}", envelope.text),
    );
    outcome.artifacts = envelope.artifacts;
    outcome.findings = envelope.findings;
    outcome
}
