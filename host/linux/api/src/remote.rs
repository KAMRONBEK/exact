//! The addresses a Linux app may open or read, and the requests its plan may declare.
use super::{App, Provider};
use exact_plan::Plan;

/// The compiler expands path arguments. An argument must never select an authority.
pub fn read_url(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    let host = rest.split(['/', '?']).next().unwrap_or_default();
    if host.contains(['@', '{', '}']) || url.contains(['#', '\\']) {
        return false;
    }
    let Ok(authority) = host.parse::<http::uri::Authority>() else {
        return false;
    };
    let name = authority.host();
    if name.is_empty() || (name.len() != host.len() && authority.port_u16().is_none()) {
        return false;
    }
    match scheme {
        "https" => true,
        "http" => matches!(name, "127.0.0.1" | "[::1]"),
        _ => false,
    }
}

pub fn web_link(value: &str) -> bool {
    let base = value.split('#').next().unwrap_or_default();
    value.starts_with("https://") && read_url(base) && value.chars().all(|c| !c.is_control())
}

// Reserve host facts before matching operations. A URL cannot claim the
// same slot and a second slot cannot masquerade as the same source.
pub(crate) fn window_sources(
    plan: &Plan,
    provider: Provider,
) -> Result<std::collections::BTreeSet<usize>, String> {
    let mut ids = std::collections::BTreeSet::new();
    let mut names = std::collections::BTreeSet::new();
    for (id, source) in plan.sources.iter().enumerate() {
        let name = plan.str(source.name);
        if !names.insert(name) {
            return Err("duplicate Linux data source".into());
        }
        if matches!(name, "exactPage" | "exactViewport") {
            if !provider.data_commands() && !plan.split_source(source.name) {
                return Err("Linux window facts require a window presenter".into());
            }
            ids.insert(id);
        }
    }
    Ok(ids)
}

pub(crate) fn network(app: &App, plan: &Plan) -> Result<(), String> {
    if app.provider(plan).submits() && plan.app_id != app.id {
        return Err("use the declared app id for Linux submissions".into());
    }
    let mut sources = window_sources(plan, app.provider(plan))?;
    for call in plan.modules.iter() {
        if call.source.0 as usize >= plan.sources.len() || !sources.insert(call.source.0 as usize) {
            return Err("each Linux module operation needs its own source".into());
        }
    }
    for read in plan.fetches.iter() {
        let method = plan.str(read.method);
        let body = plan.str(read.body);
        let source = plan
            .sources
            .get(read.source.0 as usize)
            .ok_or("missing Linux source")?
            .name;
        if method != "GET" && plan.resources.iter().any(|r| r.source == source) {
            let query = match body {
                "graphql" => {
                    exact_plan::launch_set::is_readonly_graphql_document(plan.str(read.document))
                }
                "json" => plan
                    .fetch_parts(read.params)
                    .any(|(name, _)| name == "query"),
                _ => false,
            };
            if method != "POST" || !query {
                return Err("a Linux resource needs GET or a read-only GraphQL POST".into());
            }
        }
        let valid = match method {
            "GET" => body.is_empty() && read.headers.is_empty(),
            "POST" | "PATCH" => {
                matches!(body, "" | "json" | "graphql")
                    && read.headers.len <= 1
                    && plan.fetch_parts(read.headers).all(|(name, value)| {
                        name.eq_ignore_ascii_case("content-type")
                            && value == "application/json"
                            && !body.is_empty()
                    })
            }
            _ => false,
        };
        if !valid
            || !sources.insert(read.source.0 as usize)
            || plan.str(read.origin) == Plan::SERVING_ORIGIN
            || !read_url(plan.str(read.url))
        {
            return Err("Linux needs GET or a JSON POST or PATCH over HTTPS or numeric loopback HTTP without custom headers".into());
        }
    }
    if sources.len() != plan.sources.len() {
        return Err("Linux needs a declared URL for every remote source".into());
    }
    Ok(())
}
