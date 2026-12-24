use contract_syntax::ExternalPaths;
use contract_types::routes::{external_conflict, under_prefix};
use serde_json::Value;

/// Keep the route restrictions identical for checking and publication.
pub fn reserved_literals_refusal(plan: &exact_plan::Plan) -> Option<&'static str> {
    if !plan.route_params.is_empty() || !plan.redirects.is_empty() {
        return Some(
            "web_routes.reserved_literals requires routes without typed parameters or redirects",
        );
    }
    let rows = plan.routes.iter().filter(|r| !r.notfound);
    let static_pages = rows
        .clone()
        .any(|r| plan.str(r.pages) == exact_plan::STATIC_PAGES);
    (static_pages && exact_route::loc::overlapping_captures(rows.map(|r| plan.str(r.pattern))))
        .then_some(
            "With static pages, web_routes.reserved_literals requires disjoint capture patterns",
        )
}

/// The routes `web_routes.separate` names, which the web build must load separately
/// (LLP 1177.022.000 D3).
pub fn separate_routes(manifest: &Value, plan: &exact_plan::Plan) -> Result<Vec<String>, String> {
    let options = &manifest["web_routes"];
    let Some(entries) = options.get("separate") else {
        return Ok(Vec::new());
    };
    let names: Vec<String> = serde::Deserialize::deserialize(entries)
        .map_err(|_| "Use an array of route names in web_routes.separate")?;
    if names.is_empty() {
        return Ok(names);
    }
    if options["client_shell"] == true {
        return Err("Remove web_routes.separate or web_routes.client_shell. A client shell publishes one document for every route".into());
    }
    if plan.routes.iter().filter(|r| !r.notfound).count() < 2 {
        return Err("web_routes.separate needs an app with two or more routes".into());
    }
    for name in &names {
        match plan.routes.iter().find(|r| plan.str(r.name) == name) {
            None => {
                return Err(format!(
                    "web_routes.separate names {name:?}, which routes does not declare"
                ))
            }
            Some(row) if row.notfound => {
                return Err(format!(
                    "Remove {name:?} from web_routes.separate. It is the notfound route"
                ))
            }
            Some(_) => {}
        }
    }
    Ok(names)
}

/// Top-level directories reserved for files written by the web publisher.
pub const WEB_OUTPUT_DIRECTORIES: &[&str] = &[
    ".exact",
    ".well-known",
    "assets",
    "drawers",
    "exact-app-modules",
    "exact-pkg",
    "exact-texts",
    "head",
    "regions",
    "routes",
    "sdui",
    "snapshots",
    "worlds",
];

/// Read the same declarations for Contract checking and publication.
pub fn external_paths(manifest: &Value) -> Result<ExternalPaths, String> {
    let prefixes = read_paths(manifest, "external_paths")?;
    let exact = read_paths(manifest, "external_exact")?;
    for path in &exact {
        if prefixes.iter().any(|p| under_prefix(path, p)) {
            return Err(format!(
                "Remove web_routes.external_exact entry {path:?} covered by external_paths"
            ));
        }
    }
    Ok(ExternalPaths { prefixes, exact })
}

fn read_paths(manifest: &Value, key: &str) -> Result<Vec<String>, String> {
    let Some(entries) = manifest["web_routes"].get(key) else {
        return Ok(Vec::new());
    };
    let exact = key == "external_exact";
    let covers = |path: &str, entry: &str| {
        if exact {
            path == entry
        } else {
            under_prefix(path, entry)
        }
    };
    let invalid =
        || format!("Use root-relative paths with unreserved segments in web_routes.{key}");
    let paths: Vec<String> = serde::Deserialize::deserialize(entries).map_err(|_| invalid())?;
    for (index, path) in paths.iter().enumerate() {
        let tail = path.strip_prefix('/').ok_or_else(invalid)?;
        let root = tail.split('/').next().unwrap();
        if !(exact && path == "/") && tail.split('/').any(|s| !exact_route::loc::plain_literal(s))
            || root.starts_with("__exact")
            || WEB_OUTPUT_DIRECTORIES.contains(&root)
            || matches!(root, "_exact" | "index.html" | "404.html" | "routes.json")
        {
            return Err(format!(
                "Remove reserved or invalid web_routes.{key} entry {path:?}"
            ));
        }
        if paths[..index]
            .iter()
            .any(|p| covers(p, path) || covers(path, p))
        {
            return Err(format!(
                "Remove overlapping web_routes.{key} entry {path:?}"
            ));
        }
    }
    for url in [&manifest["web_entries"], &manifest["web"]["url_states"]]
        .into_iter()
        .filter_map(Value::as_array)
        .flatten()
        .filter_map(Value::as_str)
    {
        let path = url.split(['?', '#']).next().unwrap();
        if paths.iter().any(|entry| covers(path, entry)) {
            return Err(format!(
                "Remove {url} from static publication or web_routes.{key}"
            ));
        }
    }
    Ok(paths)
}

/// Refuse an entry that claims a path the static web host answers for a
/// redirect or a route, and record the entries for link checking.
pub fn admit_external_paths(
    file: &mut contract_syntax::File,
    manifest: &Value,
) -> Result<(), String> {
    let paths = external_paths(manifest)?;
    if paths.is_empty() {
        return Ok(());
    }
    if let Some(routes) = &file.routes {
        let shell = manifest["web_routes"]["client_shell"] == true;
        // A route with `pages=` waits for its evaluated page list (`check_table`).
        let rows = routes
            .rows
            .iter()
            .filter(|r| !r.notfound && !r.fields.iter().any(|f| f.name == "pages"))
            .map(|r| (&r.pattern, false, !shell && !r.pattern.contains("/:")));
        let redirects = routes
            .redirects
            .iter()
            .map(|r| (&r.from_pattern, true, false));
        for (pattern, redirect, document) in rows.chain(redirects) {
            if let Some(refusal) = external_conflict(&paths, pattern, redirect, None, document) {
                return Err(refusal);
            }
        }
    } else if paths.exact.iter().any(|path| path == "/") {
        return Err("Remove / from web_routes.external_exact because this app serves /".into());
    }
    file.names.vnext_mut().external_paths = paths;
    Ok(())
}
