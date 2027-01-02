//! Check a distribution profile or prepare and publish updates.
use super::*;

/// Validate a profile and optional recovery pair without publishing (LLP 1209.002 D2).
fn policy(request: &Request) -> Outcome {
    let profile_raw = request.string("profile").unwrap_or("app-store");
    let profile = match DistributionProfile::parse(profile_raw) {
        Ok(p) => p,
        Err(refusal) => return profile_refusal(profile_raw, refusal),
    };
    if request.path("recovery").is_some() != request.path("candidate").is_some() {
        return Outcome::refused(vec![Diagnostic::new(
            ids::CLI_MISSING_ARGUMENT,
            "Supply both --recovery and --candidate for update admission.",
        )]);
    }
    let mut verdict = "admitted-no-evolution-check";
    if let (Some(rec_path), Some(cand_path)) = (request.path("recovery"), request.path("candidate"))
    {
        #[derive(serde::Deserialize)]
        #[serde(untagged)]
        enum Receipt {
            State(EvolutionManifest),
            Native(exact_module_schema::local::Release),
        }
        let read = |p: &Path| read_json::<Receipt>(p).map_err(|e| format!("{}: {e}", p.display()));
        let (rec, cand) = match (read(&rec_path), read(&cand_path)) {
            (Ok(r), Ok(c)) => (r, c),
            (Err(e), _) | (_, Err(e)) => {
                return Outcome::refused(vec![Diagnostic::new(ids::CLI_ARGUMENT_MALFORMED, e)
                    .fix(super::super::help::step(
                        "push",
                        "Show OTA manifest options",
                    ))]);
            }
        };
        let check = match (rec, cand) {
            (Receipt::State(a), Receipt::State(b)) => check_beta_ota_evolution(&a, &b)
                .map(|_| "rollback-safe")
                .map_err(|e| format!("{e:?}")),
            (Receipt::Native(linked), Receipt::Native(candidate)) => {
                linked.check(&candidate).map(|_| "native-surface-contained")
            }
            _ => Err("Compare two ExactModules.json records or two evolution manifests.".into()),
        };
        verdict = match check {
            Ok(v) => v,
            Err(refusal) => {
                let mut out = Outcome::new(
                    json!({
                        "profile": profile.as_str(),
                        "admitted": false,
                        "published": false,
                        "verdict": format!("{refusal}"),
                    }),
                    format!("push refused: {refusal}"),
                );
                out.findings.push(
                    Diagnostic::new(
                        ids::PUSH_EVOLUTION_REFUSED,
                        format!("The candidate failed the compatibility check: {refusal}"),
                    )
                    .fix(super::super::help::step("push", "Show OTA check options")),
                );
                return out;
            }
        };
    }
    if !request.flag("check") {
        return Outcome::refused(vec![Diagnostic::new(
            ids::PUSH_UNAVAILABLE,
            "This CLI cannot publish over-the-air updates. No update was uploaded.",
        )
        .fix(Fix::command(
            "Check the distribution profile locally without publishing",
            Applicability::PossiblyWrong,
            ["exact", "push", "--check", "--profile", profile.as_str()],
        ))]);
    }
    let mut out = Outcome::new(
        json!({
            "profile": profile.as_str(),
            "admitted": true,
            "published": false,
            "verdict": verdict,
        }),
        format!(
            "Local check ({}) completed with {verdict}. No update was published.",
            profile.as_str()
        ),
    );
    out.findings
        .extend(crate::ops::signing::source_warning(&request.cwd));
    out
}

/// Check iOS source, publish a Mac build or compare prepared releases (LLP 1209.002.000 D3).
pub fn push(request: &Request) -> Outcome {
    if request.host == Some("ios") {
        let usage = "Use exact push ios --check --against RECORD_SHA256:EXECUTABLE. For prepared updates use exact push --ios-build without a host.";
        let Some(selected) = request.string("against") else {
            return expressions::unchecked(refuse(usage.into()));
        };
        if !request.flag("check")
            || request.flag("publish")
            || request.flag("stage")
            || request
                .args
                .iter()
                .any(|(&key, arg)| key != "against" && arg.is_some())
        {
            return expressions::unchecked(refuse(usage.into()));
        }
        return match expressions::Build::load(&request.cwd, selected) {
            Ok(build) => build.receipt(build.check_source(&request.cwd).unwrap_or_else(refuse)),
            Err(error) => expressions::unchecked(refuse(error)),
        };
    }
    // With prepared updates, `--keys` names the folder whose roots.json explains a later root.
    let prepared = request.path("bootstrap").is_some() || request.path("set").is_some();
    let source = ["against", "keys", "commit", "sequence"]
        .iter()
        .any(|arg| request.arg(arg).is_some() && !(prepared && *arg == "keys"));
    let configured = request.args.values().all(Option::is_none)
        && contract::delivery_file(&request.cwd).is_file()
        && contract::Manifest::read(&request.cwd)
            .is_ok_and(|app| app.json["host"]["macos"].is_object());
    if source
        || configured
        || (request.host == Some("macos") && request.path("bootstrap").is_none())
    {
        return mac_push::run(request).unwrap_or_else(|e| refuse(e.to_string()));
    }
    if request.host == Some("macos") {
        let bootstrap = request.path("bootstrap").unwrap();
        if let Err(error) = exact_delivery::prepare::mac_build(&bootstrap) {
            return refuse(format!(
                "Use the Mac release's bundled delivery.json. {error}"
            ));
        }
    }
    let Some(selected) = request.string("ios-build") else {
        return compare(request, None);
    };
    match expressions::Build::load(&request.cwd, selected) {
        Ok(build) => build.receipt(compare(request, Some(&build))),
        Err(error) => expressions::unchecked(refuse(format!(
            "iOS expressions and styles not checked. {error}"
        ))),
    }
}

fn refuse(message: String) -> Outcome {
    Outcome::refused(vec![Diagnostic::new(ids::PUSH_UPDATE_REFUSED, message)
        .lost("No update was staged or published.")
        .fix(super::super::help::step(
            "push",
            "Inspect the check and stage inputs",
        ))])
}

pub(super) const PLAN_NEEDS: exact_delivery::prepare::PlanNeeds =
    exact_delivery::prepare::PlanNeeds {
        installed: plan_needs,
        persisted: persisted_pair,
    };

/// A plan that this toolchain cannot read stays pending, as the receipt says.
fn read_plan(bytes: &[u8]) -> Result<Option<exact_plan::Plan>, String> {
    use exact_plan::collection::{Admission, CollectionPlan};
    let origin = || {
        CollectionPlan::decode_with_paging(bytes, Admission::Open, |bytes, admission| {
            CollectionPlan::decode_with_account(bytes, admission, CollectionPlan::decode_extended)
        })
    };
    Ok(exact_macos::build::comparison_plan(bytes)?.or_else(|| Some(origin().ok()?.into_plan())))
}

pub(super) fn persisted_pair(
    prior: &[u8],
    plan: &[u8],
    newest: Option<&[u8]>,
) -> Result<bool, String> {
    match (read_plan(prior)?, read_plan(plan)?) {
        (Some(prior), Some(plan)) => {
            let newest = newest.map(read_plan).transpose()?.flatten();
            exact_plan_observe::check_persisted_change(&prior, &plan, newest.as_ref())?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

fn plan_needs(
    manifest: &exact_delivery::BundleManifest,
    (prior, scripted): (&[u8], bool),
    (name, plan): (&str, &[u8]),
    ibc: Option<&[u8]>,
    newest: Option<&[u8]>,
    prefix: &exact_delivery::prepare::AssetPrefix<'_>,
) -> Result<bool, String> {
    if manifest.target == "macos-arm64" {
        let candidate = read_plan(plan)?;
        if let Some(plan) = &candidate {
            exact_apple_tool::build::images::check_pictures(plan, manifest, prefix)?;
            if read_plan(prior)?.is_some_and(|p| p.declared_defaults().is_empty())
                && !plan.declared_defaults().is_empty()
            {
                return Err("The first field default needs a new Mac build. Ship a new build before this update.".into());
            }
        }
        return Ok(candidate.is_some());
    }
    if manifest.target != "ios-arm64" {
        return Ok(false);
    }
    let candidate = read_plan(plan)?;
    // A lone plan stays pending. A module or a second plan would pass with no check at all.
    let alone = ibc.is_none() && exact_delivery::plan_asset_names(manifest).count() < 2;
    if candidate.is_none() && !name.is_empty() && !alone {
        return Err(format!("Cannot read {name}. Rebuild the candidate with this version of Exact, or check it with the version that built it."));
    }
    let prior = read_plan(prior)?;
    exact_apple_tool::build::delivery::check_ios_bytecode(
        manifest,
        candidate.as_ref(),
        ibc,
        prior.as_ref().filter(|_| !scripted),
    )
    .map_err(|why| match name {
        "" => why,
        _ => format!("{name}: {why}"),
    })?;
    let newest = newest.map(read_plan).transpose()?.flatten();
    candidate.map_or(Ok(false), |plan| {
        let stores = |plan: &Option<exact_plan::Plan>| {
            plan.as_ref().map(exact_plan::Plan::root_settings_required)
        };
        if name == "origin.plan"
            && plan.root_settings_required()
            && stores(&prior) == Some(false)
            && stores(&newest) != Some(true)
        {
            return Err("The installed iOS app has no settings store; ship a new build before adding a persisted state.".into());
        }
        exact_apple_tool::build::delivery::check_prepared_ios_update(prior.as_ref(), &plan, manifest, prefix)?;
        Ok(true)
    })
}

fn compare(request: &Request, ios: Option<&dyn exact_delivery::prepare::PlanCheck>) -> Outcome {
    if request.path("set").is_some()
        || request.flag("publish")
        || request.string("fleet-sha256").is_some()
    {
        return sets::run(request, ios);
    }
    if request.path("bootstrap").is_none()
        && ios.is_none()
        && !request.flag("stage")
        && request.string("expect").is_none()
        && request.string("out").is_none()
    {
        return policy(request);
    }
    if request.string("profile").is_some() {
        return refuse("Use --profile for a policy check without a bootstrap.".into());
    }
    let (Some(bootstrap), Some(recovery), Some(candidate)) = (
        request.path("bootstrap"),
        request.path("recovery"),
        request.path("candidate"),
    ) else {
        return refuse(
            "Supply --bootstrap, --recovery and --candidate for --check or --stage.".into(),
        );
    };
    let (state, stage) = match (
        request.flag("check"),
        request.flag("stage"),
        request.string("expect"),
        request.string("out"),
    ) {
        (true, false, None, None) => ("checked", None),
        (false, true, Some(digest), Some(out)) if !out.trim().is_empty() => {
            ("staged", Some((digest, request.cwd.join(out))))
        }
        _ => return refuse("Use --check alone, or --stage with --expect and --out.".into()),
    };
    let mut plan_decoding = "pending";
    match exact_delivery::prepare::compare_with(
        &bootstrap,
        &recovery,
        &candidate,
        stage,
        ios,
        PLAN_NEEDS,
        |app, old, new| {
            exact_linux_api::delivery::package::compare(app, old, new)?;
            plan_decoding = "passed";
            Ok(())
        },
    ) {
        Ok(receipt) => {
            let saved = if receipt.saved_states {
                "checked"
            } else {
                "not checked"
            };
            let text = format!(
                "{state} {} against recovery {} with supplied bootstrap {} (provenance unverified). \
                 Plan decoding {plan_decoding}. Saved states {saved}. Comparison {}",
                receipt.target, receipt.recovery.sequence, receipt.bootstrap_sha256, receipt.comparison
            );
            Outcome {
                result: json!({
                    "state":state,"target":receipt.target,"bootstrap_sha256":receipt.bootstrap_sha256,
                    "bootstrap_provenance":"unverified","recovery":receipt.recovery,"release":receipt.release,
                    "manifest_sha256":receipt.manifest_sha256,"manifest_bytes":receipt.manifest_bytes,
                    "comparison":receipt.comparison,"plan_decoding":plan_decoding,
                    "saved_states":if receipt.saved_states {"checked"} else {"not checked"}
                }),
                text,
                artifacts: receipt
                    .files
                    .into_iter()
                    .map(|(path, blob)| exact_op::Artifact {
                        path: path.display().to_string(),
                        bytes: blob.bytes,
                        revision: exact_delivery::encode_hex(blob.sha256),
                    })
                    .collect(),
                findings: crate::ops::signing::root_warning(
                    request,
                    &[receipt.root],
                    receipt.release.is_some(),
                )
                .into_iter()
                .collect(),
                ..Outcome::default()
            }
        }
        Err(e) => refuse(format!("Update comparison refused: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use exact_plan::{builder::PlanBuilder, TypeKind, Value};

    #[test]
    fn a_state_that_is_already_out_does_not_hold_a_fix_of_an_app_without_a_store() {
        let plan = |persist| {
            let mut b = PlanBuilder::new(1, 1);
            let number = b.primitive(TypeKind::Number);
            let init = b.constant(&Value::Number(0.0));
            let slot = b.slot("count", number, init);
            b.set_slot_persist(slot, persist);
            b.finish().unwrap().encode()
        };
        let (without, with) = (plan(false), plan(true));
        let manifest: exact_delivery::BundleManifest = serde_json::from_value(serde_json::json!({
            "target": "ios-arm64", "runtime_abi": 1, "plan_format": exact_plan::FORMAT_VERSION,
            "grants": [], "linked_capabilities": [],
            "schema": {"min_read": 0, "max_read": 0, "writes": 0},
            "assets": {"origin.plan": exact_delivery::Blob {
                sha256: exact_trust::sha256_bytes(&with), bytes: with.len() as u64,
            }},
        }))
        .unwrap();
        let check = |newest| {
            super::plan_needs(
                &manifest,
                (&without, false),
                ("origin.plan", &with),
                None,
                newest,
                &|_| unreachable!(),
            )
        };
        for newest in [None, Some(without.as_slice())] {
            assert!(check(newest).unwrap_err().contains("settings store"));
        }
        check(Some(&with)).unwrap();
    }
}
