//! What this computer can build: `exact setup` and the refusals of `exact build`.
use super::*;

pub(super) const WINDOWS_IOS: &str = "Run the iOS build on macOS with Xcode. EXACT_REMOTE_IOS_HOST identifies a planned host only. This CLI cannot start a remote job.";

pub(in crate::ops) fn detect_host_env(target: ReleasePlatform) -> HostEnvironment {
    let has_xcode = cfg!(target_os = "macos")
        && xcode_sdk(target).is_some_and(|sdk| has_sdk(&developer_dir::selected().0, sdk.platform));
    let has_android_sdk = target == ReleasePlatform::Android
        && exact_toolchain_api::android_sdk::root().is_some_and(|root| {
            exact_toolchain_api::android_sdk::resolve_platform_jar(&root, true).is_ok()
        });
    let has_remote_ios_host =
        std::env::var("EXACT_REMOTE_IOS_HOST").is_ok_and(|s| !s.trim().is_empty());
    HostEnvironment {
        has_xcode,
        has_android_sdk,
        has_remote_ios_host,
        game_module: false,
    }
}

pub(in crate::ops) fn current_target() -> Target {
    Target::parse(TARGET).unwrap_or(Target::MacArm64)
}

/// Keep the platform refusal distinct from a missing build tool. Installed
/// Android builders supply prebuilt libraries and need no local Rust toolchain.
pub(super) fn plan_host(
    platform: ReleasePlatform,
    stage: Option<&Path>,
    app: Option<&Path>,
) -> exact_toolchain_api::Result<HostBuildMode> {
    let env = detect_host_env(platform);
    let remote_plan = app.is_some() && env.has_remote_ios_host;
    if cfg!(windows) && platform == ReleasePlatform::Ios && !remote_plan {
        return Err(Refusal::new("setup.remote-ios-required", WINDOWS_IOS));
    }
    let mode = plan_host_target(current_target(), platform, env)
        .map_err(|refusal| xcode_not_selected(platform, refusal))?;
    if platform == ReleasePlatform::Android {
        let core = std::env::var_os("EXACT_TOOLCHAIN_ROOT").map(PathBuf::from);
        let from_source = stage.is_none() && core.is_none();
        let unavailable = |why| Refusal::new("setup.missing-android-prerequisite", why);
        exact_android_tool::hybrid_preflight(from_source, app).map_err(unavailable)?;
        // The build reads app.ts only after it has compiled its own tools, which takes minutes.
        // Windows builds no Android app with an app.ts and says so itself.
        if !cfg!(windows) && app.is_some_and(|app| app.join("app.ts").is_file()) {
            contract::ts_driver().map_err(|e| unavailable(e.message))?;
            exact_js_ts_build::Tools::resolve().map_err(|e| unavailable(e.to_string()))?;
        }
        if let Some(dir) = stage {
            exact_android_tool::check_stage(dir).map_err(unavailable)?;
        }
        #[cfg(windows)]
        if let (None, Some(root)) = (stage, core) {
            installed::windows_recipe(&root, app).map_err(unavailable)?;
        }
    }
    Ok(mode)
}

/// Windows can plan an iOS development build. It never starts one.
pub(super) fn block_ios(plan: &mut Outcome) {
    plan.result["state"] = json!("blocked");
    plan.result["blockers"] = json!([WINDOWS_IOS]);
    let text = format!("\nBuild blocked. {WINDOWS_IOS}");
    plan.text.push_str(&text);
}

pub(super) fn windows_ios_refusal() -> Outcome {
    host_unavailable(Refusal::new("setup.remote-ios-required", WINDOWS_IOS))
}

pub(super) fn host_unavailable(refusal: Refusal) -> Outcome {
    Outcome::refused(vec![Diagnostic::new(
        ids::BUILD_HOST_UNAVAILABLE,
        refusal.reason,
    )
    .actual(refusal.code)
    .fix(Fix::command(
        "Check build prerequisites on this host",
        Applicability::PossiblyWrong,
        ["exact", "setup", "--check", "--json"],
    ))])
}

/// `exact setup [--check]`: verifies developer host triple and Web/iOS/Android build readiness.
/// In an app's folder it also names what the app's Android build needs.
pub fn setup(request: &Request) -> Outcome {
    let host = current_target();
    let mut targets = serde_json::Map::new();
    let mut lines = vec![format!("setup ({})", host.tag())];
    for (name, platform) in [
        ("web", ReleasePlatform::Web),
        ("ios", ReleasePlatform::Ios),
        ("macos", ReleasePlatform::Macos),
        ("linux", ReleasePlatform::Linux),
        ("windows", ReleasePlatform::Windows),
        ("android", ReleasePlatform::Android),
    ] {
        let android = platform == ReleasePlatform::Android && !cfg!(windows);
        let service_gaps = match platform {
            ReleasePlatform::Windows => super::service_probes::windows_service_gaps(),
            ReleasePlatform::Linux => super::service_probes::linux_service_gaps(),
            ReleasePlatform::Ios => super::service_probes::watchos_service_gaps(),
            _ => Vec::new(),
        };
        let readiness = plan_host(platform, None, android.then_some(&request.cwd))
            .map_err(|e| e.reason)
            .and_then(|mode| {
                if platform == ReleasePlatform::Linux {
                    use exact_linux_api::Provider::*;
                    for kind in [Plain, Local, Reads] {
                        crate::ops::linux::probe(kind, &[])?;
                    }
                }
                let mut notes = Vec::new();
                if platform == ReleasePlatform::Windows {
                    if let Some(w_note) = crate::ops::windows::setup()? {
                        notes.push(w_note);
                    }
                }
                notes.extend(service_gaps.iter().cloned());
                let note = (!notes.is_empty()).then(|| notes.join("; "));
                Ok((mode, note))
            });
        let row = match readiness {
            Ok((mode, note)) => {
                let mode = json!(mode);
                let tag = mode.as_str().expect("string build mode");
                lines.push(format!("  {name} ready ({tag})"));
                let mut row = json!({ "ready": true, "mode": mode, "remedy": null });
                if let Some(note) = note {
                    lines.push(format!("    {note}"));
                    row["note"] = json!(note);
                }
                row
            }
            Err(reason) => {
                lines.push(format!("  {name} unavailable — {reason}"));
                let mut row = json!({ "ready": false, "mode": null, "remedy": reason });
                if !service_gaps.is_empty() {
                    let note = service_gaps.join("; ");
                    lines.push(format!("    {note}"));
                    row["note"] = json!(note);
                }
                row
            }
        };
        targets.insert(name.to_owned(), row);
    }
    Outcome::new(
        json!({ "host": host.tag(), "check_only": request.flag("check"), "scope": "host-prerequisites", "targets": targets }),
        lines.join("\n"),
    )
}
