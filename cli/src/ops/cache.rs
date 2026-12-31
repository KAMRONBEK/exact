use exact_diag::{ids, Diagnostic};
use exact_native_cache::Cache;
use exact_op::{Outcome, Request};

pub fn run(request: &Request) -> Outcome {
    let refuse = |id, text: String| Outcome::refused(vec![Diagnostic::new(id, text)]);
    let mode = request.target.as_deref().unwrap_or("stats");
    if !matches!(mode, "stats" | "verify" | "prune" | "why") {
        let usage = "choose stats, why, verify or prune";
        return refuse(ids::CLI_UNEXPECTED_ARGUMENT, usage.into());
    }
    match Cache::report(mode) {
        Ok((mut result, mut text)) => {
            if mode == "prune" {
                if let Ok(Some((app_id, removed))) =
                    crate::ops::release::service_probes::clean_dev_background_schedules(
                        &request.cwd,
                    )
                {
                    result["background_schedules_removed"] = serde_json::json!(removed);
                    if removed > 0 {
                        text.push_str(&format!(
                            "\nremoved {removed} development background schedule(s) for {app_id}"
                        ));
                    }
                }
            }
            Outcome::new(result, text)
        }
        Err(e) => refuse(ids::CLI_INTERNAL, format!("Cache {mode} failed. {e}")),
    }
}
