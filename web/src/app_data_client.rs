//! The instance of `app.ts` that the sources of `dataActor` share.
use crate::events::Template;
use crate::plan::Plan;
use crate::routes::{operations, refusable_tabs, select_template};
use exact_plan::{ResourcesId, ResourcesRow};
use std::path::Path;

/// The instance of `app.ts` that `dataActor` keeps (LLP 1192 D1).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Client {
    sources: Vec<String>,
    /// What the `net.websocket` lines of `app.ts` allow, as sources of a content security policy.
    pub(crate) sockets: Vec<String>,
}

impl Client {
    pub(super) fn has_source(&self, name: &str) -> bool {
        self.sources.iter().any(|source| source == name)
    }

    pub(super) fn read(
        manifest: &serde_json::Value,
        app: &Path,
    ) -> Result<Option<Self>, Box<exact_diag::Diagnostic>> {
        let sources = manifest["dataActor"]["sources"].as_array();
        let sources: Vec<_> = (sources.into_iter().flatten())
            .filter_map(|name| Some(name.as_str()?.to_owned()))
            .collect();
        if sources.is_empty() {
            return Ok(None);
        }
        let refused = |message: String| {
            let fix = "Correct dataActor in app.json, or the grants of app.ts";
            Box::new(crate::diagnostic::refusal(
                crate::diagnostic::STATIC,
                format!("dataActor: {message}"),
                fix,
            ))
        };
        for (key, instead) in [
            ("auth", "Account apps end their sources with the login"),
            ("rust", "Implement its sources in app.ts"),
        ] {
            let blocked = match key {
                "auth" => !manifest[key].is_null(),
                _ => {
                    !manifest[key]["module"].is_null()
                        && !exact_library_build::drawing_only_module(app)
                }
            };
            if blocked {
                return Err(refused(format!(
                    "remove it for the web, or remove {key}. {instead}"
                )));
            }
        }
        let entry = crate::modules::app_web_entry(app);
        if let Some(entry) = entry.filter(|_| crate::modules::app_sources(manifest)) {
            return Err(refused(format!(
                "app.ts holds its sources, but modules/web/{entry} takes precedence. Move the exports of modules/web to app.ts"
            )));
        }
        let source = std::fs::read_to_string(app.join(super::MODULE))
            .map_err(|e| refused(format!("cannot read app.ts: {e}")))?;
        let grants =
            exact_js_ts_build::check_app_grants(&source).map_err(|e| refused(e.message.into()))?;
        let lines = grants.map_or_else(Vec::new, |grants| grants.sockets);
        let sockets = sockets(&lines).map_err(refused)?;
        Ok(Some(Self { sources, sockets }))
    }

    /// The script that loads `app.ts` and keeps the instance (`app-client.js`).
    pub(super) fn runtime(&self, plan: &Plan, trusted: bool, loader: &str, load: &str) -> String {
        let source = select_template(include_str!("app-client.js"), "trusted", trusted);
        // The blocks of the first are inside the others.
        let source = select_template(&source, "restart", restarts(plan));
        let source = select_template(&source, "guards", !plan.route_guards.is_empty());
        let source = select_template(&source, "reset", resets(plan));
        let list = |names: &[String]| serde_json::json!(names).to_string();
        crate::events::compact_script(&source)
            .replace("/*sources*/", &list(&self.sources))
            .replace("/*sockets*/", &list(&self.sockets))
            .replace(
                "/*bind*/",
                if plan.facts.app_module.links_wasm() {
                    ".then(m=>{m['exact:host']?.($wasmHost);return m})"
                } else {
                    ""
                },
            )
            .replace("/*loader*/", loader)
            .replace("/*load*/", load)
    }
}

/// Whether each call of a source of `app.ts` gives one value, and no later one. A `dataActor` can
/// give later ones.
pub(crate) fn answers_once(plan: &Plan, name: &str) -> bool {
    let module = &plan.facts.app_module;
    let streams = module.local_imports && module.iterator_sources.contains(name);
    let shared = module.client.as_ref().is_some_and(|c| c.has_source(name));
    !(streams || shared)
}

/// Whether the script can reset the router, by an action or by a guard that refuses a tab.
pub(crate) fn resets(plan: &Plan) -> bool {
    plan.router.is_some() && (operations(plan).reset || refusable_tabs(plan))
}

/// Whether the client of a resource can end while its page stays open: by a reset, or by a sign-out
/// in another tab.
pub(super) fn row_restarts(plan: &Plan, row: &ResourcesRow) -> bool {
    let client = plan.facts.app_module.client.as_ref();
    let source = plan.str(row.source);
    client.is_some_and(|client| client.has_source(source))
        && (resets(plan) || !plan.route_guards.is_empty())
}

pub(crate) fn restarts(plan: &Plan) -> bool {
    // A reset ends the pages of a resource without a retry.
    plan.resources.iter().enumerate().any(|(id, row)| {
        plan.pagination(ResourcesId(id as u32)).is_none() && row_restarts(plan, row)
    })
}

/// Makes the end of the client part of the turn that resets the router (`reset-rows.js`).
pub(super) fn wire(plan: &Plan, runtime: &mut String) -> Result<(), String> {
    if plan.facts.app_module.client.is_none() || !resets(plan) {
        return Ok(());
    }
    runtime.after("function release(){", "$clientTurn();")
}

fn sockets(lines: &[String]) -> Result<Vec<String>, String> {
    use exact_grants::{Grant, GrantSet};
    let grants = GrantSet::parse(&lines.join("\n"))?;
    let address = |origin: &exact_grants::Origin, below: &str| {
        let port = match (origin.scheme.as_str(), origin.port) {
            ("ws", 80) | ("wss", 443) => String::new(),
            (_, port) => format!(":{port}"),
        };
        format!("{}://{below}{}{port}", origin.scheme, origin.host)
    };
    let sources = grants.iter().map(|grant| match grant {
        Grant::WebSocket(origin) => Ok(address(origin, "")),
        Grant::WebSocketSubdomains(origin) => Ok(address(origin, "*.")),
        Grant::WebSocketScheme(scheme) => Ok(format!("{scheme}:")),
        _ => Err("a page cannot tell which hosts are on the local network. Replace `net.websocket local-network` in app.ts by the origin of each server".to_owned()),
    });
    sources.collect()
}
