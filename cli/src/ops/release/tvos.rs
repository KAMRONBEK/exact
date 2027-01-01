use super::*;
use exact_apple_tool::build::tvos;

pub(super) fn build(request: &Request) -> Outcome {
    let unsupported = request.args.iter().any(|(&k, v)| {
        v.is_some() && !matches!(k, "sdk" | "out" | "variant" | "max-sites" | "max-memory")
    }) || request.flags.iter().any(|(&k, &v)| v && k != "json");
    if unsupported || request.string("sdk") != Some("simulator") {
        return Outcome::refused(vec![Diagnostic::new(ids::CLI_ARGUMENT_MALFORMED,
            "Use exact build tvos --sdk simulator with optional --out, --variant, --max-sites and --max-memory. Device archives are unavailable.")]);
    }
    let entry = request.cwd.join("app.contract");
    let plan = match contract::compile_path_ported_for_target(&entry, "tvos") {
        Ok(contract::PortCompiled::Ordinary(plan, map)) => {
            // Check the same arms as check_target, then package the smaller plan.
            if let Some((full, _)) = map.unpruned() {
                if let Err(reason) = tvos::admit(&request.cwd, full) {
                    return reason.outcome_of(request.argv.clone());
                }
            }
            plan
        }
        Ok(contract::PortCompiled::Collection(_)) => {
            return source_finding("tvos", tvos::COLLECTION.into())
        }
        Err(errors) => {
            return source_finding(
                "tvos",
                errors
                    .into_iter()
                    .map(|e| e.message)
                    .collect::<Vec<_>>()
                    .join("\n"),
            )
        }
    };
    match tvos::build(&request.cwd, &output(request, "tvos"), &plan) {
        Ok(bundle) => Outcome::new(
            serde_json::json!({
                "target":"tvos","release":false,"sdk":"simulator","profile":"direct",
                "build_mode":"standalone","permits_native_code_ota":false,
                "privacy_manifest":null,"symbol_archive":null,"bundle":bundle
            }),
            format!("Built {}", bundle.display()),
        ),
        Err(reason) => reason.outcome_of(request.argv.clone()),
    }
}
