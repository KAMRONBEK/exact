//! Offline publisher boundary (LLP 1265.000 D2). Embed the worker-independent
//! script so an installed CLI never searches the app for executable tooling.

use super::{usage, Diagnostic, DistributionProfile, Outcome, ReleasePlatform, Request};
use exact_diag::{ids, Applicability, Fix};
use serde_json::{json, Value};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const HANDOFF: &str = include_str!("../../../toolchain/expo_handoff.py");
const ARCHIVE: &str = include_str!("../../../toolchain/mobile_archive.py");
const PUBLISHER: &str = include_str!("../../../toolchain/mobile_release.py");

/// Why a store package cannot be made for the chosen variant.
pub(super) fn refused_variant(request: &Request) -> Option<Outcome> {
    let approved = request.string("store-input").is_some()
        || request.verb == "release" && request.string("from-export").is_some();
    (approved && contract::variant().is_some()).then(|| usage("A store package has the identity of its approved input. Leave out --variant and unset EXACT_VARIANT."))
}

pub fn publish(request: &Request) -> Outcome {
    if let Some(refusal) = refused_variant(request) {
        return refusal;
    }
    match request.host {
        Some("ios") => export(request, ReleasePlatform::Ios, DistributionProfile::AppStore),
        Some("android") => export(request, ReleasePlatform::Android, DistributionProfile::Play),
        _ => usage("Choose ios or android."),
    }
}

fn inspection(host: &str, profile: &str, store: Value) -> Outcome {
    let mut text = format!("{host} {profile} signing prerequisites");
    if store["ready"] == true {
        text.push_str(" available. Use --out with the same approved input to export.");
    } else {
        for reason in store["blockers"].as_array().into_iter().flatten() {
            if let Some(reason) = reason.as_str() {
                text.push_str(&format!("\n  {reason}"));
            }
        }
    }
    Outcome::new(
        json!({"target":host, "profile":profile, "state":"inspection", "signed":false, "store":store}),
        text,
    )
}

pub(super) fn export(
    request: &Request,
    platform: ReleasePlatform,
    profile: DistributionProfile,
) -> Outcome {
    let (host, format) = match (platform, profile) {
        (ReleasePlatform::Ios, DistributionProfile::AppStore) => ("ios", "ipa"),
        (ReleasePlatform::Android, DistributionProfile::Play) => ("android", "aab"),
        _ => return usage("--store-input requires ios with app-store or android with play."),
    };
    let build = request.verb == "build";
    let plan = build && request.flag("plan");
    let inspect = !build && request.string("out").is_none();
    let out = request.string("out").unwrap_or("");
    if build
        && (!request.flag("release")
            || request.flag("unsigned")
            || request.flag("allow-unpinned-host-pack")
            || ["sdk", "host-pack", "bundle-id"]
                .iter()
                .any(|k| request.string(k).is_some()))
    {
        return usage(
            "Use --release with --store-input and --expect. Omit development and stamp options.",
        );
    }
    let (eas, existing) = if build {
        (None, None)
    } else {
        (request.string("eas"), request.string("from-export"))
    };
    let worker = request.string("store-input");
    let replay = existing.is_some();
    if replay && (worker.is_some() || eas.is_none()) {
        return usage("Use --from-export with --eas and omit --store-input.");
    }
    if eas.is_some_and(|path| path.trim().is_empty()) {
        return usage("Supply a destination file with --eas.");
    }
    let (root, approval) = match (worker.or(existing), request.string("expect")) {
        (None, None)
            if inspect
                && eas.is_none()
                && request.string("version").is_none()
                && request.string("build-number").is_none() =>
        {
            (std::path::PathBuf::new(), String::new())
        }
        (Some(root), Some(digest))
            if !root.trim().is_empty()
                && digest.len() == 64
                && digest.bytes().all(|b| b.is_ascii_hexdigit()) =>
        {
            (request.cwd.join(root), digest.to_ascii_lowercase())
        }
        _ if eas.is_some() => {
            return usage(
                "Supply --store-input or --from-export and its approved --expect SHA-256.",
            )
        }
        _ => return usage("Supply both --store-input <directory> and --expect <SHA-256>."),
    };
    if !inspect && !plan && out.trim().is_empty() {
        return usage("Supply a fresh --out directory for local export.");
    }
    let unpublished = |message: String| {
        Diagnostic::new(ids::BUILD_PRODUCER_UNAVAILABLE, message)
            .lost("No store package was published.")
    };
    let refuse = |message: String| Outcome::refused(vec![unpublished(message)]);
    if let (true, "ios", Some(input), false) = (cfg!(windows), host, worker, inspect || plan) {
        // Only release can check the EAS destination. Omitting --out makes it read-only.
        let mut argv = vec!["exact"];
        if let Some(policy) = eas {
            argv.extend(["release", "ios", "--eas", policy]);
        } else {
            argv.extend(["build", "ios", "--release", "--plan", "--out", out]);
            argv.extend(["--profile", profile.as_str()]);
        }
        if let Some(version) = request.string("version") {
            argv.extend(["--version", version]);
        }
        if let Some(number) = request.string("build-number") {
            argv.extend(["--build-number", number]);
        }
        if request.flag("strict") {
            argv.push("--strict");
        }
        argv.extend(["--store-input", input, "--expect", &approval]);
        let title = "Check the approved archive on Windows without exporting it";
        let needs_mac = unpublished("Export the iOS archive on macOS with Xcode.".into());
        let check = Fix::command(title, Applicability::None, argv);
        return Outcome::refused(vec![needs_mac.fix(check)]);
    }
    let (check, _) = super::super::check::check_source(request, "app.contract", false, None);
    if exact_op::Verdict::of(&check.findings, request.flag("strict")) != exact_op::Verdict::Pass {
        return Outcome::refused(check.findings);
    }
    let output = (|| -> std::io::Result<_> {
        let mut cmd = Command::new("python3");
        cmd.current_dir(&request.cwd).args(["-I", "-B"]);
        // Load only the shipped modules, even when the app has files of the same name.
        let scripts;
        if eas.is_some() {
            scripts = tempfile::tempdir()?;
            std::fs::write(scripts.path().join("mobile_archive.py"), ARCHIVE)?;
            std::fs::write(scripts.path().join("mobile_release.py"), PUBLISHER)?;
            std::fs::write(scripts.path().join("expo_handoff.py"), HANDOFF)?;
            cmd.arg("-c").arg("import sys; sys.path.insert(0, sys.argv.pop(1)); import expo_handoff; expo_handoff.cli()")
                .arg(scripts.path());
        } else {
            cmd.arg("-");
        }
        cmd.arg(host).arg(root).arg(&approval).args([
            out,
            request.string("version").unwrap_or(""),
            request.string("build-number").unwrap_or(""),
        ]);
        if let Some(policy) = eas {
            cmd.arg(policy)
                .arg(if replay { "handoff" } else { "worker" });
        } else {
            cmd.arg(match (inspect, plan) {
                (true, _) => "inspect",
                (_, true) => "plan",
                _ => "export",
            });
        }
        let piped = Stdio::piped;
        let mut child = cmd.stdin(piped()).stdout(piped()).stderr(piped()).spawn()?;
        // A plan must leave the app untouched even if its temporary directory is in the app.
        // Python reads both files from stdin and reports an early exit on stderr.
        if let (None, Some(mut to)) = (eas, child.stdin.take()) {
            let _ = to
                .write_all(ARCHIVE.as_bytes())
                .and_then(|()| to.write_all(PUBLISHER.as_bytes()));
        }
        child.wait_with_output()
    })();
    let output = match output {
        Ok(out) if out.status.success() => out,
        Ok(out) => return refuse(String::from_utf8_lossy(&out.stderr).trim().to_string()),
        Err(_) if inspect && approval.is_empty() => {
            return inspection(
                host,
                profile.as_str(),
                json!({
                    "ready":false,"store_qualified":false,
                    "blockers":["Install Python 3.9 or later on PATH to inspect the publisher."]
                }),
            );
        }
        Err(e) => return refuse(format!("Store export requires Python 3.9 or later. {e}")),
    };
    let Ok(store) = serde_json::from_slice::<Value>(&output.stdout) else {
        return refuse("Invalid publisher response.".to_owned());
    };
    if replay {
        let (state, text) = if inspect {
            (
                "inspection",
                "Approved export verified. Use --out to prepare EAS Submit files.",
            )
        } else {
            ("handoff", "Approved export verified.")
        };
        let mut outcome = Outcome::new(
            json!({"target":host, "profile":profile.as_str(), "state":state, "signed":false, "store":store}),
            text,
        );
        if !inspect {
            handoff(&mut outcome, &request.cwd.join(out), &store);
        }
        return outcome;
    }
    if inspect {
        return inspection(host, profile.as_str(), store);
    }
    let state = if plan { "prepared" } else { "exported" };
    let mut dir = request.cwd.join(out);
    if eas.is_some() {
        dir.push("export");
    }
    let mut outcome = Outcome::new(
        json!({
            "target":host, "profile":profile.as_str(), "release":true, "format":format,
            "state":state, "build_mode":"offline", "privacy_manifest":null,
            "permits_native_code_ota":profile.permits_native_code_ota(),
            "plan_digest":store["plan"], "signed":!plan,
            "symbol_archive":(!plan).then(|| dir.join("symbols.zip")),
            "bundle":(!plan).then(|| dir.join(format!("app.{format}"))), "store":store,
        }),
        if plan {
            format!("{host} {format} input prepared. Signing prerequisites unchecked.")
        } else {
            let kind = if store["rehearsal"] == true {
                "rehearsal"
            } else {
                "local"
            };
            format!(
                "{host} {format} {kind} export in {}. Store acceptance unverified.",
                dir.display()
            )
        },
    );
    artifacts(&mut outcome, &dir, &store);
    if let Some(recipe) = store.get("submission") {
        handoff(&mut outcome, &request.cwd.join(out).join("submit"), recipe);
    }
    outcome
}

fn handoff(outcome: &mut Outcome, dir: &Path, recipe: &Value) {
    artifacts(outcome, dir, recipe);
    let argv = recipe["argv"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect::<Vec<_>>();
    outcome.text.push_str(&format!(
        "\nEAS Submit files in {}. Nothing uploaded.\nInventory SHA-256 {}\nReview the destination and distribution settings before running from that directory\n  {}",
        dir.display(), recipe["expect"].as_str().unwrap_or_default(), argv.join(" ")
    ));
}

fn artifacts(outcome: &mut Outcome, dir: &Path, store: &Value) {
    if let Some(files) = store["files"].as_object() {
        for (name, blob) in files {
            outcome.artifacts.push(exact_op::Artifact {
                path: dir.join(name).display().to_string(),
                bytes: blob["bytes"].as_u64().unwrap_or_default(),
                revision: blob["sha256"].as_str().unwrap_or_default().into(),
            });
        }
    }
    if let Some(digest) = store["receipt_sha256"].as_str() {
        let receipt = dir.join("receipt.json");
        outcome.artifacts.push(exact_op::Artifact {
            bytes: receipt.metadata().map(|m| m.len()).unwrap_or_default(),
            path: receipt.display().to_string(),
            revision: digest.into(),
        });
    }
}
