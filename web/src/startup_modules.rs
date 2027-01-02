//! The modules that a page's script imports as it starts, requested beside that script
//! (LLP 1191 D2.3). A script in a file names them only once it has arrived.
use crate::{app_data::esm, native_route, plan::Plan, regions};
use crate::{projection::escape, resource::quote, route_loading};
use exact_plan::Value;
use std::collections::BTreeMap;

type Files = BTreeMap<String, Vec<u8>>;

/// The end of a published import map, and the start of the inline boot after it.
const BOOT: &str = "</script><script>{";

/// The boot adds links at its end, because importing a module here would run it before the page's
/// runtime. The publication server knows a boot by its first statement.
const LINKS: &str = ";for(const href of[$hrefs])document.head.append(Object.assign(document.createElement('link'),{rel:'modulepreload',href}))";
const FETCH_LINKS: &str = ";for(const href of[$hrefs])document.head.append(Object.assign(document.createElement('link'),{rel:'preload',as:'fetch',crossOrigin:'',href}))";

/// One module as a script spells its import, and the addresses that the import fetches.
struct Module {
    import: String,
    mapped: Option<String>,
    addresses: Vec<String>,
    fetches: Vec<String>,
}

fn fixed(address: String) -> Module {
    Module {
        import: format!("import({})", quote(&address)),
        mapped: None,
        addresses: vec![address],
        fetches: Vec::new(),
    }
}

/// `app.ts` / `app.rs` with the files that it imports, unless the app's own module holds its sources.
fn app_module(plan: &Plan, files: &Files) -> Option<Module> {
    let module = &plan.facts.app_module;
    if !module.has_standalone_asset() {
        return None;
    }
    let mut entry = fixed(format!("/{}", module.asset_path));
    if module.typescript {
        entry.mapped = Some(format!(
            "import({})",
            quote(regions::data_split::APP_IMPORT)
        ));
    }
    if let Some(directory) = module.asset_path.strip_suffix("m0.mjs") {
        let imported = files.keys().filter(|name| name.starts_with(directory));
        let imported = imported.filter(|name| **name != module.asset_path);
        entry
            .addresses
            .extend(imported.map(|name| format!("/{name}")));
    }
    for name in &module.extra_modules {
        let address = format!("/{name}");
        if !entry.addresses.contains(&address) {
            entry.addresses.push(address);
        }
    }
    for wasm in &module.wasm_paths {
        let fetch = format!("/{wasm}");
        if !entry.fetches.contains(&fetch) {
            entry.fetches.push(fetch);
        }
    }
    Some(entry)
}

/// Whether every reader's page at `url` calls `app.ts` as it opens. A guard, or a gate that the
/// browser decides, can keep the module from ever loading.
fn asks_app(plan: &Plan, url: &str) -> bool {
    let Ok(runner) = plan.boot(url) else {
        return false;
    };
    !regions::guarded_page(plan, &runner)
        && plan.resources.iter().any(|row| {
            esm::resource(plan, row)
                && plan.module_named(plan.str(row.source)).is_none()
                && row.each.is_empty()
                && row.gate.iter().all(|id| {
                    let gate = plan.arg(id).expr;
                    !native_route::opens_otherwise(plan, gate)
                        && matches!(runner.eval_root(gate), Ok(Value::Bool(true)))
                })
        })
}

/// The session imports the host in a microtask. The host then imports the
/// provider. Request both together when a resource reads on startup.
fn opening_sources(plan: &Plan) -> Option<(Module, Module)> {
    let modules = &plan.facts.modules;
    if !modules.app_sources || modules.account_sources || !plan.routes.is_empty() {
        return None;
    }
    let entry = modules.loaders.get("app")?;
    let sources = crate::app_data::source_names(plan);
    let reads = plan.resources.iter().any(|row| {
        row.each.is_empty()
            && row.gate.is_empty()
            && sources.iter().any(|name| name == plan.str(row.source))
    });
    if !reads {
        return None;
    }
    let host = crate::modules::host_address(plan)?;
    Some((
        fixed(host),
        fixed(crate::modules::address(plan, entry, true)),
    ))
}

/// Request the dependencies that a startup script would otherwise discover as it runs.
pub(crate) fn request(plan: &Plan, documents: &[(String, String)], files: &mut Files) {
    let mut starts: Vec<_> = crate::modules::host_address(plan)
        .map(fixed)
        .into_iter()
        .collect();
    // A page that sleeps until its first input starts no motion before it.
    if !(plan.resources.is_empty() && crate::tx_lazy::can_wait_for_input(plan)) {
        starts.extend(
            crate::motion::addresses(plan).map(|(address, engine)| Module {
                import: format!("import('{address}')"),
                mapped: None,
                addresses: vec![address],
                fetches: vec![engine],
            }),
        );
    }
    let app = app_module(plan, files);
    if starts.is_empty() && app.is_none() {
        return;
    }
    let sources = opening_sources(plan);
    let mut changed = Files::new();
    let mut previous = std::collections::BTreeSet::new();
    let mut scripts = Vec::new();
    let mut imported = vec![None; starts.len() + app.is_some() as usize];
    for (url, file) in documents {
        let Some(html) = files.get(file).and_then(|b| std::str::from_utf8(b).ok()) else {
            continue;
        };
        // External scripts stay fixed until all documents have been read. Inline
        // imports and the decision to load the app still belong to each page.
        let paths = route_loading::startup_files(html);
        if previous != paths {
            previous = paths;
            scripts.clear();
            scripts.extend(
                previous
                    .iter()
                    .filter_map(|&path| std::str::from_utf8(files.get(path)?).ok()),
            );
            imported.fill(None);
        }
        let app = app
            .as_ref()
            .filter(|_| match plan.facts.route_options.client_shell {
                // The one document opens at every address.
                true => crate::routes::requests::samples(plan).all(|url| asks_app(plan, &url)),
                false => asks_app(plan, url),
            });
        let mut addresses: Vec<&String> = Vec::new();
        if let Some((host, provider)) = &sources {
            if html.contains(&host.import) && html.contains(&provider.import) {
                addresses.extend(&host.addresses);
                addresses.extend(&provider.addresses);
            }
        }
        let mut fetches: Vec<&String> = Vec::new();
        for (module, found) in starts.iter().chain(app).zip(&mut imported) {
            if html.contains(&module.import) {
                // An inline script names the entry, but the entry can still need a carrier and Wasm.
                if module.fetches.is_empty() {
                    continue;
                }
                addresses.extend(module.addresses.iter().skip(1));
            } else if *found.get_or_insert_with(|| {
                scripts.iter().any(|script| {
                    script.contains(&module.import)
                        || module
                            .mapped
                            .as_ref()
                            .is_some_and(|alias| script.contains(alias))
                })
            }) {
                addresses.extend(&module.addresses);
            } else {
                continue;
            }
            fetches.extend(&module.fetches);
        }
        if addresses.is_empty() && fetches.is_empty() {
            continue;
        }
        let Some(head) = html.find("</head><body") else {
            continue;
        };
        let map = html[head..].find(r#"<script type="importmap">"#);
        // A browser that takes one import map ignores it after a module request, so a page with a
        // map in its body asks behind it. A map of the site's own head is before the links.
        let (at, requests): (_, String) = if let Some(map) = map.map(|at| head + at) {
            let boot = html[map..].find(BOOT).map(|at| map + at);
            let end = boot.and_then(|at| Some(at + html[at..].find("}</script>")?));
            let Some(end) = end else { continue };
            let mut requests = String::new();
            if !addresses.is_empty() {
                let list: Vec<_> = addresses.iter().map(|address| quote(address)).collect();
                requests.push_str(&LINKS.replace("$hrefs", &list.join(",")));
            }
            if !fetches.is_empty() {
                let list: Vec<_> = fetches.iter().map(|address| quote(address)).collect();
                requests.push_str(&FETCH_LINKS.replace("$hrefs", &list.join(",")));
            }
            (end, requests)
        } else {
            let mut requests = String::new();
            for address in &addresses {
                requests.push_str(&format!(
                    r#"<link rel="modulepreload" href="{}">"#,
                    escape(address)
                ));
            }
            for address in &fetches {
                requests.push_str(&format!(
                    r#"<link rel="preload" as="fetch" href="{}" crossorigin>"#,
                    escape(address)
                ));
            }
            (head, requests)
        };
        let html = [&html[..at], &requests, &html[at..]].concat();
        changed.insert(file.clone(), html.into_bytes());
    }
    files.extend(changed);
}
