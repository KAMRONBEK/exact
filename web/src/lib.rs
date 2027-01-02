//! The static web tier: settled Contract trees become documents (LLP 1172.011 E1, E14).
#![forbid(unsafe_code)]

// Suites of `tests/` that are also modules here name the crate as they do outside.
#[cfg(test)]
extern crate self as exact_static_web;

mod activation_cache;
pub(crate) mod active;
pub(crate) use active::events;
mod address_check;
pub(crate) mod admission;
mod agent_manifest;
mod animation_start;
mod disclosure;
mod press_haptic;
mod press_keys;
mod shortcuts;
mod svg_refs;
mod tooltip;
pub use agent_manifest::{build_recorded_with_agent_manifest, build_with_agent_manifest};
mod embed_build;
pub use embed_build::{build_embed, build_recorded_embed};
pub use route_embed::EmbedBuild;
mod app_data;
mod autofocus;
mod baked_arms;
#[doc(hidden)]
pub use app_data::{rust_snapshot, RustBakeEntry, RustBakeRefusal};
pub(crate) mod assets;
pub use assets::named_files;
pub(crate) mod binding_elide;
pub(crate) mod bindings;
mod build_entry;
pub(crate) use build_entry::build_for;
#[cfg(test)]
use build_entry::compile_publication;
use build_entry::compile_publication_warned;
pub use build_entry::{
    build, build_dev, build_in_session, build_recorded, build_recorded_with_measure,
    build_recorded_with_test_hooks, build_unmeasured, build_with_cold_entries,
    build_with_page_drawer_for_lab, build_with_test_hooks, check, DevSession,
};
mod build_inputs;
use build_inputs::OpenStage;
mod build_prepare;
use build_prepare::{
    finish_edit, lower_plan, prepare, prepare_checked, prepare_for, prepare_recorded, Compiled,
    Prepared, ResolveInput,
};
pub use build_prepare::{Build, ColdEntries};
pub mod build_record;
pub(crate) mod census;
pub mod chunk_api;
pub(crate) mod commands;
pub(crate) mod component_factories;
mod control;
#[path = "control/emission.rs"]
mod control_emission;
pub(crate) mod css_sheet;
mod decorations;
mod delivery;
pub(crate) mod derive;
pub(crate) mod diagnostic;
mod dial;
mod drawing;
#[doc(hidden)]
pub mod drawing_layout;
mod focus;
mod font_pieces;
mod list_hint;
mod list_window;
mod local_collection;
mod uniform;
#[doc(hidden)]
pub use exact_session_host::edit_timing;
pub(crate) mod expr;
mod formats;
mod ground;
mod grouped;
pub(crate) mod head;
mod height_drag;
mod hint_fit;
pub(crate) mod image_decoder;
pub(crate) mod image_fade;
mod img_dims;
mod kept_pictures;
mod keyframes;
mod known_values;
pub(crate) mod leaf_updates;
mod leaving;
mod list_maximum;
mod live_reads;
mod live_replies;
pub(crate) mod lowering;
pub(crate) mod markup;
pub(crate) mod media;
pub(crate) mod mode;
pub(crate) mod module_edit;
pub(crate) mod modules;
pub(crate) mod motion;
pub(crate) mod mutation;
mod native_caption;
pub(crate) mod native_route;
pub(crate) mod number_rows;
mod option_color;
mod option_lines;
mod orientation_lock;
mod outbound;
pub(crate) mod output;
mod output_measure;
mod translation_edit;
pub use output_measure::CheckJobs;
mod page_data;
pub use output_measure::{report_largest_page, Measure};
mod offline;
mod page_motion;
mod page_scroll;
mod paint_edit;
mod paint_ranges;
pub(crate) mod plan;
mod preview;
pub use preview::{needs_dev_origin, preview_policy, uses_preview_paths, DEV_ORIGIN};
pub(crate) mod projection;
pub(crate) mod provenance;
mod provisional;
pub use provisional::{Listen, Provisional};
mod read_atoms;
#[cfg(test)]
#[path = "../tests/support/record-index.rs"]
pub(crate) mod recorded;
pub(crate) mod region_tx;
pub(crate) mod regions;
mod reports;
pub mod request;
mod request_answers;
pub(crate) mod resource;
mod resource_heading;
pub(crate) mod route_documents;
pub mod route_embed;
pub(crate) mod route_loading;
pub(crate) mod route_results;
mod route_scroll;
pub(crate) mod route_window;
pub(crate) mod routes;
pub mod sanitize;
mod scroll_clip;
mod scroll_start;
mod scroll_zoom;
pub mod sdui;
mod shapes;
pub(crate) mod snapshot;
mod startup_modules;
mod static_pages;
mod swipes;
mod tab_keys;
pub(crate) mod test_hooks;
mod text_fit;
mod text_ranges;
mod texts;
mod tint;
pub(crate) mod tokens;
pub(crate) mod turn_work;
pub(crate) mod tx_lazy;
mod tx_opt;
mod tx_patch;
mod tx_wake;
pub(crate) mod url_inputs;
mod view_texts;
mod view_that_fits;
pub(crate) mod viewport_list;
mod viewport_pointer;
mod visit_inputs;
mod visit_status;
mod visit_writes;
mod wakelock;
mod wall_time;
pub(crate) mod web_keep;
pub(crate) mod web_persist;
mod webmcp;
mod window_mode;
pub mod witness;
pub use world::{Compile as CompileSurfaces, Module as SurfaceModule};
mod woff2;
pub(crate) mod world;

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use exact_diag::Diagnostic;
#[cfg(test)]
use exact_op::Envelope;
use serde_json::json;
use sha2::{Digest, Sha256};

pub use admission::{
    check_options, check_session, check_session_with_jobs, check_source, test_sources_build,
};
pub use diagnostic::{build_usage, usage};
pub use provenance::why;
pub use tokens::{Design, SourceEdit, TokenEdit};
pub use web_persist::TestSettings;

fn prepare_inner(
    options: &Build,
    census: &mut census::Census,
    router_cache: &mut plan::RouterCache,
    faces: &mut assets::Faces,
    recording: Option<&build_record::Recording<'_>>,
    cold_entries: ColdEntries,
    drawing_transport: drawing::Transport,
    app: &Path,
    compiled: &exact_plan::Plan,
    map: &contract::SourceMap,
    (admitted, manifest_bytes, title): (&contract::Manifest, &[u8], &str),
    publication: &build_inputs::Publication,
    resolve: &mut ResolveInput,
    preparing: contract_syntax::progress::Phase,
) -> Result<Prepared, Box<Diagnostic>> {
    use contract_syntax::progress::phase_for;
    use diagnostic::{input_error, invalid, refusal, INPUT};
    census.development = options.development;
    census.fragment.clone_from(&options.fragment);
    if let Some(root) = &options.fragment {
        census.fragment_mode = Some(format!("--exact-mode-{root}--"));
    }
    let edit_measure = census.edit_only;
    let timed = || edit_measure.then(edit_timing::start).flatten();
    let manifest = &admitted.json;
    let authored = compiled;
    census.restored = web_persist::restored(compiled);
    let mut compiled = compiled.clone();
    lower_plan(&mut compiled, admitted, !options.development)?;
    let mut expansions = std::borrow::Cow::Borrowed(map.expansions());
    let mut moved = known_values::Moved::new();
    if !options.development && !census.check_only {
        let settled = known_values::settle(compiled, &expansions)
            .map_err(input_error("Repair the plan expression"))?;
        compiled = settled.plan;
        expansions = std::borrow::Cow::Owned(settled.notes);
        moved = settled.moved;
    }
    let reading = timed();
    let compiled_text = map.compiled_sources().collect::<BTreeMap<_, _>>();
    let build_inputs::Sources {
        mut inputs,
        mut editable_inputs,
    } = build_inputs::read(
        app,
        map,
        manifest_bytes,
        &compiled_text,
        publication,
        census.paint.is_some(),
    )?;
    finish_edit(
        reading,
        "read input graph",
        || json!({"bytes":inputs.values().map(Vec::len).sum::<usize>()}),
    );
    let comparing = timed();
    let standalone = options.fragment.is_none() && census.embed.is_none();
    let offline = offline::declared(&manifest).filter(|_| standalone);
    census.offline &= offline.is_some();
    // The page around a fragment or an embedded module owns the fit.
    let document_fit =
        (manifest["web_viewport_fit"].as_str()).filter(|_| standalone && !census.outer_fit);
    if let Some(fit) = document_fit {
        projection::props::settle_fits(&mut compiled, fit, census.test_hooks);
    }
    let grouped_pointer = if options.fragment.is_none() {
        let grouped = grouped::pointer_checks(&compiled);
        let templates =
            (manifest["web_image_templates"].as_object()).is_some_and(|names| !names.is_empty());
        census.pointer = viewport_pointer::lower(&mut compiled, templates, census.embed.is_some());
        if !options.development && census.embed.is_none() {
            census.pointer.lower_media_styles(&mut compiled, templates);
        }
        grouped
    } else {
        grouped::PointerChecks::default()
    };
    let mut pointer_local_insets = projection::styles::reads_local_inset(&census.pointer.css);
    resource::sources::omit_unread_viewport(&mut compiled, &mut expansions);
    census.row_markup = None;
    let readers_plan = plan::Plan::new(&compiled);
    // A later action can select an inset expression absent from the opening markup.
    if expr::dataset::has_custom_properties(&readers_plan) {
        for text in compiled.strings.iter().filter(|s| {
            s.contains("--exact-")
                || s.as_bytes()
                    .windows(4)
                    .any(|w| w.eq_ignore_ascii_case(b"var("))
        }) {
            // A template can split an inset name across strings. Never feed an
            // unbounded fragment to the recursive CSS reader.
            if !contract_lower::dataset::custom_value(text) {
                pointer_local_insets = u32::MAX;
                break;
            }
            pointer_local_insets |= projection::styles::reads_local_inset(text);
        }
    }
    let mut replies =
        live_replies::Replies::read(manifest, &readers_plan, map, options.development).map_err(
            input_error("Check the event_streams and web_live_markdown declarations in app.json"),
        )?;
    let mut readers = markup::row::Readers::inspect(&readers_plan, map, app, &mut replies)?;
    let mut app_module = app_data::esm::AppModule::default();
    let mut app_source_maps = recording
        .filter(|r| r.app_source_maps)
        .map(|_| BTreeMap::new());
    let mut type_warning = None;
    // The names of the inputs that only the app's module comes from.
    let mut module_inputs = std::collections::BTreeSet::new();
    let app_data_wasm_sha256 =
        match resource::sources::preserve_viewport_rows(&mut compiled, |plan| {
            app_data::specialize(
                plan,
                map,
                app,
                manifest,
                census.test_hooks,
                options.development,
                census.check_only,
                census.app_code.as_mut(),
                census.app_bundle.as_mut(),
                resolve,
                app_source_maps.as_mut(),
            )
        })? {
            Some(app_data::Input::Owned(module)) => {
                app_module = module;
                None
            }
            Some(app_data::Input::TypeScript(modules, module)) => {
                // bundle_local_esm already checks against the generated local module interfaces.
                if !module.checked_by_bundler() {
                    type_warning =
                        app_data::types::check(app, authored, map, &modules, None, None)?;
                }
                module_inputs.extend(modules.keys().cloned());
                inputs.extend(modules);
                app_module = module;
                None
            }
            Some(app_data::Input::AppCode {
                ts_inputs,
                ts_sources,
                code_files,
                direct,
                module,
            }) => {
                if !ts_inputs.is_empty() && !module.checked_by_bundler() {
                    type_warning = app_data::types::check(
                        app,
                        authored,
                        map,
                        &ts_inputs,
                        Some(&ts_sources),
                        direct.as_ref(),
                    )?;
                }
                module_inputs.extend(ts_inputs.keys().cloned());
                inputs.extend(ts_inputs);
                for (name, bytes) in code_files {
                    inputs.insert(name.into(), bytes);
                }
                app_module = module;
                None
            }
            Some(app_data::Input::Wasm(digest)) => Some(digest),
            None => None,
        };
    OpenStage::Routes.report(options, census)?;
    let location_params = routes::location_params(&compiled);
    let location_rows = routes::location_rows(&compiled, &location_params);
    let locations = routes::CheckedLocations::new(&location_rows);
    let _theme_tables = exact_plan_kernel_helpers::bridge::hold_theme_tables(&compiled);
    let mut plan = plan::Plan::new(&compiled);
    page_scroll::media_headers(&plan, &census.pointer);
    plan.event_fields = Some(map.event_fields());
    plan.expansions = Some(&expansions);
    plan.moved = Some(&moved);
    plan.places = Some((map, app));
    readers.check_baked(&plan, &mut replies, map, app)?;
    plan.facts.replies = replies;
    plan.locations = Some(&locations);
    #[cfg(test)]
    census.observe_routes(&mut plan);
    census.length_stops =
        bindings::stops::Stops::collect(&plan, map, &publication.graph.sources[0].path);
    plan.facts.development = options.development;
    census.app_id = manifest["app"]["id"].as_str().map(str::to_owned);
    plan.facts.app_id = census.app_id.clone();
    plan.facts.kept_pictures =
        kept_pictures::read(manifest, &plan).map_err(input_error(kept_pictures::FIX))?;
    output::check_declared_paths(&plan, manifest)?;
    routes::codec::read_options(&mut plan, manifest)
        .map_err(input_error("Check web route options in app.json"))?;
    plan.facts.route_options.embedded = census.embed.is_some();
    plan.facts.route_options.hosted = census.embed.is_some() || options.fragment.is_some();
    if census.embed.is_none() && census.fragment.is_none() && routes::declared(&plan).reset {
        let key = route_window::app_id_hash(&plan, census.app_id.as_deref());
        let script = concat!("<script>", include_str!("past-page.js"), "</script>");
        let drop = web_persist::drop_restored(census);
        let script = web_persist::with_drop(script, drop.as_deref());
        plan.facts.route_options.fresh = Some(script.replace("/*app.key*/", &key));
        plan.facts.route_options.restored = drop;
    }
    if standalone {
        let compact = (plan.routes.iter())
            .filter(|route| routes::split::compact_sheet(route))
            .map(|route| plan.str(route.name).to_owned());
        let sheets = map.declared_modals().iter().cloned().chain(compact);
        plan.facts.route_options.sheets = sheets.collect();
    }
    census.read_settings(manifest, &plan)?;
    plan.facts.mounted_refs = census.mounted_refs;
    census.web_auth = contract::web_auth(manifest).ok().flatten();
    census.webpage_origin = manifest["app"]["origin"]
        .as_str()
        .or_else(|| manifest["app"]["webpageOrigin"].as_str())
        .map(str::to_owned);
    if commands::selected(&plan).scheme {
        let id = manifest["app"]["id"]
            .as_str()
            .ok_or_else(|| refusal(INPUT, "setScheme needs an app id", "Set app.id in app.json"))?;
        let digest = Sha256::digest(id.as_bytes());
        census.scheme_cookie = Some(commands::SchemeCookie {
            name: format!("exact-scheme-{digest:x}"),
            path: commands::scheme_path(&plan)
                .map_err(input_error("Choose a cookie-safe app base path"))?,
        });
    }
    page_motion::admit(&mut plan, standalone)?;
    let fix = "Check the web settings in app.json and the referenced files under assets/";
    let mut collected = assets::collect(
        &plan,
        app,
        standalone.then_some(manifest),
        &manifest["web_image_templates"],
        census.asset_cache.as_deref(),
        !census.edit_only,
        faces,
        resolve,
    )
    .map_err(input_error(fix))?;
    for (name, why) in &collected.refused {
        census.record_refusal(format!("asset:{name}"), *input_error(fix)(why.clone()));
    }
    if standalone && collected.reads > 0 {
        let icons = admitted.check_files(app, "web");
        icons.map_err(input_error("Correct the icon or `assets` in app.json"))?;
    }
    #[cfg(test)]
    {
        census.asset_work = (collected.reads, collected.hashed);
    }
    plan.facts.asset_dims = std::sync::Arc::new(collected.dims());
    plan.facts.asset_urls = std::sync::Arc::new(collected.urls());
    plan.facts.route_options.head_scroll_padding = collected.site_head.scroll_padding;
    plan.facts.templates = std::sync::Arc::new(collected.templates);
    if let Some(client) = &app_module.client {
        collected.head_sources.connect(&client.sockets);
    }
    if !app_module.fetch_origins.is_empty() {
        collected.head_sources.connect(&app_module.fetch_origins);
    }
    plan.facts.data_symbols = projection::props::artwork::data_symbols(&plan);
    let mut fonts = projection::styles::font_faces(&plan, &collected.fingerprints)
        .map_err(input_error("Use a local font file in the assets directory"))?;
    if census.embed.is_some() && !fonts.is_empty() {
        embed_build::own_faces(&mut plan, &collected.fingerprints, &fonts)
            .map_err(input_error("Use a local font file in the assets directory"))?;
        fonts.clear();
    }
    let mut assets = collected.files;
    let mut external_inputs = BTreeMap::new();
    for (name, value) in map.api_bases() {
        external_inputs.insert(format!("env:{name}"), value.as_bytes().to_vec());
    }
    let snapshot =
        snapshot::Snapshot::read(manifest.get("web"), app, &mut external_inputs, resolve)?;
    if plan.facts.replies.enabled() && (snapshot.is_some() || options.fragment.is_some()) {
        return Err(invalid(
            "Live replies require a standalone web entry",
            "Remove snapshots and fragments from the live entry",
        ));
    }
    if let Some(name) = plan.facts.replies.stream().map(|name| plan.str(name)) {
        if routes::activated(&plan, false) {
            let mut diagnostic = refusal(
                diagnostic::STATIC,
                &format!("The event stream `{name}` cannot stay connected while links replace the page"),
                "Publish every route with `render=build`, and remove route parameters, queries, guards and `navigate` handlers. Or follow the stream in an app without routes",
            );
            diagnostic.range = provenance::declared(map, name, app).ok().flatten();
            return Err(diagnostic.into());
        }
    }
    plan.facts.drawings = drawing::Drawings::read(
        manifest.get("web_drawers"),
        &plan,
        map,
        app,
        &mut external_inputs,
        &mut assets,
        drawing_transport,
        resolve,
    )
    .map_err(input_error(
        "Rebuild the app-local drawer from the Contract call and declare its fixed memory size",
    ))?;
    census.drawings = plan.facts.drawings.clone();
    world::Worlds::init(
        manifest,
        &mut plan,
        map,
        app,
        &mut external_inputs,
        &mut assets,
        options.fragment.is_some() || snapshot.is_some(),
    )?;
    world::Worlds::init_surfaces(
        manifest,
        &mut plan,
        map,
        census,
        app,
        (&mut external_inputs, &mut assets),
        options.fragment.is_some() || snapshot.is_some(),
        resolve,
    )?;
    let strings = app.join("strings");
    let mut module_reads_strings = false;
    let observe = &mut |path: &Path| {
        let resolved = resolve(path)?;
        module_reads_strings |= path.starts_with(&strings) || resolved.starts_with(&strings);
        Ok(resolved)
    };
    modules::Modules::init(manifest, &mut plan, map, app, census, &mut assets, observe)?;
    for (file, bytes) in &assets {
        if let Some(path) = file.strip_prefix("exact-app-modules/") {
            let own = format!("modules/web/{path}");
            let listed = path.starts_with("assets/") && !app.join(&own).exists();
            let name = if listed { path.into() } else { own };
            if census.modules.bundled_app_ts {
                module_inputs.insert(name.clone());
            }
            external_inputs.insert(name, bytes.clone());
        }
    }
    census.modules.address(&mut assets);
    plan.facts.modules = census.modules.clone();
    let decodes = image_decoder::selected(&plan);
    if decodes {
        collected.head_sources.read_pictures();
    }
    if decodes
        || plan.has_pictures()
        || modules::pastes_pictures(&plan)
        || modules::resizes_pictures(&plan)
        || modules::shows_picked(&plan)
    {
        collected.head_sources.pictures();
    }
    if commands::selected(&plan).model_send || modules::reads_pictures(&plan) {
        // The page reads files that it made or a person gave it by their `blob:` URLs.
        collected.head_sources.connect(&["blob:".into()]);
    }
    world::link_host_records(&mut plan, standalone && snapshot.is_none());
    if manifest["web_routes"]["report_visible_visits"] == true {
        world::link_navigation_record(&mut plan).map_err(diagnostic::input_error(
            r#"Use a routed host page that reads exactSurface("exact.navigation"), or remove web_routes.report_visible_visits"#,
        ))?;
    }
    census.worlds = plan.facts.worlds.clone();
    // The pages' policy then lets the canvases' workers start. A drawing runs its Wasm in one that the
    // page starts from text.
    plan.facts.modules.workers.own |= plan.facts.worlds.has_workers();
    plan.facts.modules.workers.verified |= plan.facts.drawings.enabled();
    let module = census
        .dev_site
        .as_ref()
        .and_then(|_| module_edit::Module::read(&app_module, &plan.facts.modules, &assets));
    app_module.attach(&mut plan, &mut assets);
    let motion_warning = motion::check(&plan, map, app, census);
    motion::Motion::init(app, &mut plan, census, &mut assets, &mut external_inputs)
        .map_err(input_error(motion::WASM_FIX))?;
    plan.facts.motion = census.motion.clone();
    media::Media::init(manifest, &mut plan, census);
    editable_inputs.retain(|name| !external_inputs.contains_key(provenance::key(name).as_ref()));
    inputs.extend(external_inputs);
    let literal_mode = !options.development && standalone && window_mode::bare(&plan).is_some();
    let previews =
        preview::Previews::admit(&plan, manifest, map, app, standalone, census.dev_previews)?;
    // Framing applies to every document, including a scriptless not-found page.
    if previews.separate()
        && (census.dev_previews || manifest["web_previews"]["editor"].is_string())
    {
        collected.head_sources.scripts();
    }
    let runtime = resource::Runtime {
        drag: height_drag::admit(&plan, map, app, snapshot.is_some())?,
        literal_mode,
        standalone,
    };
    let turn_candidate = runtime.turn_candidate(&plan);
    admission::admit(
        &plan,
        manifest,
        map,
        app,
        snapshot.is_some(),
        turn_candidate || runtime.drag,
        census,
    )?;
    let base_live = runtime.page_live(&plan, snapshot.is_some());
    census.uniform = uniform::Paint::admit(
        &plan,
        manifest,
        map,
        app,
        standalone && snapshot.is_none() && !runtime.drag && census.prepare_requests.is_none(),
        !base_live && !turn_candidate,
    )?;
    if census.uniform.is_some() {
        collected.head_sources.scripts();
    }
    page_scroll::admit(&plan, census, standalone, snapshot.is_some());
    scroll_clip::admit(&plan, census);
    let preview_head =
        previews.document_head(&census.frame_sizing, options.development, &mut assets);
    let control_mode_css = std::mem::take(&mut census.mode_css);
    let control_sides = census.sides;
    grouped::admit(&plan, map, app, census, &grouped_pointer);
    route_scroll::admit(&plan, census);
    let viewport_meta =
        projection::props::viewport_meta(&plan, options.fragment.is_some(), document_fit).map_err(
            |(site, why)| {
                let fix = if standalone {
                    "Use one constant fit. If the root's fit reads state or a resource, set web_viewport_fit"
                } else {
                    "Give the standalone document one constant viewport policy"
                };
                let mut diagnostic = refusal(diagnostic::STATIC, why, fix);
                diagnostic.range = provenance::range(map, site, app).ok();
                diagnostic
            },
        );
    let mut digest = translation_edit::digest(&inputs, &collected.fingerprints);
    if let Some(wasm) = &app_data_wasm_sha256 {
        digest.update(b"exact-app-data-wasm\0");
        digest.update(wasm.as_bytes());
    }
    let encoded_plan = plan.encode();
    digest.update(&encoded_plan);
    let router_key = digest.clone().finalize().into();
    digest.update([u8::from(options.development)]);
    if census.session_selection {
        digest.update(b"exact-session-selection\0");
    }
    let delivery_canonical =
        delivery::prepare_for_build(&options.app, options.fragment.is_some(), &mut digest)?;
    if census.agent_manifest && options.fragment.is_none() {
        digest.update(b"exact-agent-manifest\0");
    }
    digest.update(options.fragment.as_deref().unwrap_or("").as_bytes());
    let hash = format!("{:x}", digest.finalize());
    if let Some(cache) = &mut census.dev_site {
        cache.translation = (standalone
            && texts::files(&plan)
            && !map.language_documents()
            && snapshot.is_none()
            && delivery_canonical.is_none()
            && app_data_wasm_sha256.is_none()
            && !compiled_text.keys().any(|path| path.starts_with(&strings))
            && !module_reads_strings
            && module_inputs
                .iter()
                .all(|name| !name.starts_with("strings/"))
            && !sdui::publish::plan_uses_sdui(&plan))
        .then(|| translation_edit::Edit::new(app, &inputs, &plan));
    }
    // Every document follows from these inputs, so a save of app.ts alone needs no projection.
    let module = module.filter(|_| {
        standalone
            && snapshot.is_none()
            && delivery_canonical.is_none()
            && type_warning.is_none()
            && census.refusals.is_empty()
            && !sdui::publish::plan_uses_sdui(&plan)
    });
    let edit = module.and_then(|module| {
        let others = (inputs.iter()).filter(|(name, _)| !module_inputs.contains(*name));
        let assets = (&collected.fingerprints, &inputs);
        module.edit(others, &encoded_plan, cold_entries, assets)
    });
    if let (Some(edit), Some(cache)) = (&edit, &mut census.dev_site) {
        if let Some(site) = cache.reuse(edit, &hash, &plan, manifest, &collected.head_sources) {
            let witness = witness::build_witness_for_files(&compiled, &site.files, &hash);
            preparing.end(|| [("reused_files", site.files.len())]);
            return Ok(Prepared {
                plan: encoded_plan,
                assets: collected.fingerprints,
                lowering_witness: Some(witness),
                ..site
            });
        }
    }
    finish_edit(
        comparing,
        "plan admission and input digest",
        || json!({"nodes":plan.nodes.len(),"asset_reads":collected.reads,"asset_bytes_hashed":collected.hashed}),
    );
    if let Some(paint) = &mut census.paint {
        let mut environment = Sha256::new();
        for (name, bytes) in &inputs {
            if !editable_inputs.contains(Path::new(name)) {
                environment.update((name.len() as u64).to_le_bytes());
                environment.update(name);
                environment.update((bytes.len() as u64).to_le_bytes());
                environment.update(bytes);
            }
        }
        assets::fingerprint(&mut environment, &collected.fingerprints, &inputs);
        environment.update(app_data_wasm_sha256.as_deref().unwrap_or("").as_bytes());
        let environment = format!("{:x}", environment.finalize());
        census.edit_environment.clone_from(&environment);
        let delta = (|| {
            let current = paint.current.as_ref().ok_or("no retained paint baseline")?;
            let shift = paint
                .shift
                .take()
                .ok_or("edit does not replace one fixed literal")?;
            if snapshot.is_some() {
                return Err("snapshot inputs need settlement");
            }
            current.delta(
                &plan,
                (&environment, &census.pointer.css),
                paint.token,
                paint.author_color.as_deref(),
                shift,
                #[cfg(test)]
                paint.seed,
            )
        })();
        #[cfg(test)]
        {
            paint.fallback = delta.as_ref().err().copied();
        }
        paint.delta = delta.ok();
        paint.draft = Some((compiled.clone(), environment, census.pointer.css.clone()));
        if paint.delta.is_some() {
            preparing.end(|| [("paint_edits", 1)]);
            return Ok(Prepared {
                inputs_sha256: hash,
                assets: collected.fingerprints,
                ..Prepared::default()
            });
        }
    }
    plan.router_cache = Some(router_cache.for_publication(router_key));
    let comparing = timed();
    #[cfg(test)]
    if let Some(cache) = &mut census.dev_site {
        cache.projections += 1;
    }
    census.plan(&plan);
    let enumerated_urls = static_pages::enumerated_urls(&plan)?;
    let receipt = recording
        .map(|options| {
            build_record::Receipt::new(
                options,
                &hash,
                app.to_owned(),
                inputs,
                &collected.fingerprints,
                app_data_wasm_sha256.as_deref(),
                &plan,
                enumerated_urls.clone(),
            )
        })
        .transpose()?;
    drop(editable_inputs);
    let exact_paths = static_pages::parse_exact_paths(manifest)?;
    if static_pages::ignores_shell(&plan) {
        plan.facts.route_options.client_shell = false;
    }
    let routed = routes::enabled(&plan) && snapshot.is_none();
    if routed {
        regions::admit_stack_entry(&mut plan)?;
    }
    let (mut routes, mut route_table, shells) = if census.embed.is_some() {
        (
            vec![("/".into(), "index.js".into())],
            None,
            Default::default(),
        )
    } else if routed {
        let (routes, table, shells) = routes::documents(&plan, exact_paths, map.wrote_notfound())?;
        (routes, Some(table), shells)
    } else {
        // The server finds these pages by their files and needs the table for redirects alone.
        let redirects: Vec<_> = routes::redirect_rows(&plan).collect();
        let table = (!redirects.is_empty() && snapshot.is_none())
            .then(|| serde_json::to_vec(&redirects).unwrap());
        (
            routes::literal_documents(&plan, map.wrote_notfound())?,
            table,
            Default::default(),
        )
    };
    if let Some(table) = route_table.as_mut().filter(|_| routed) {
        head::populate_cold_urls(&plan, manifest, &mut routes, &shells, table)
            .map_err(|(code, why, fix)| refusal(code, why, fix))?;
    }
    if let Some(snapshot) = &snapshot {
        for url in &snapshot.url_states {
            if exact_route::canonical(url) != *url || !plan.boot(url)?.route_matches(url) {
                return Err(invalid(
                    format!("Unreachable snapshot URL {url}"),
                    "Declare a canonical URL in the routes table",
                ));
            }
            if !routes.iter().any(|(u, _)| u == url) {
                routes.push((url.clone(), format!("snapshots/{}.html", routes.len())));
            }
        }
    }
    #[cfg(test)]
    census.route_cases.clone_from(&routes);
    if options.fragment.is_none() {
        if let Some(site) = routes::split::unwitnessed(&plan, &routes)? {
            let mut diagnostic = refusal(
                diagnostic::STATIC,
                "navigationSplit belongs on the stack's root visit pane and must appear in a cold document",
                "Move the width to a pane that renders the stack's root visit",
            );
            diagnostic.range = provenance::range(map, site, app).ok();
            return Err(diagnostic.into());
        }
    }
    let snapshot_data =
        snapshot.is_some() && plan.bindings.iter().any(|b| projection::props::dataset(&b));
    let development_view = options.development && !snapshot_data;
    let without_drawing = plan
        .facts
        .drawings
        .enabled()
        .then(|| plan::Plan::new(&compiled));
    census.mixed = routed && routes.iter().any(|(url, _)| !routes::varies(&plan, url));
    output::check_document_assets(&routes, &collected.fingerprints)?;
    let mut files = assets;
    if let Some(table) = route_table {
        files.insert("routes.json".into(), table);
    }
    if snapshot.is_some() {
        files.insert(
            "routes.json".into(),
            serde_json::to_vec(&routes.iter().cloned().collect::<BTreeMap<_, _>>()).unwrap(),
        );
    }
    finish_edit(
        comparing,
        "select routes",
        || json!({"nodes":plan.nodes.len(),"routes":routes.len()}),
    );
    bindings::select_graph(&plan);
    plan.facts.tab_keys = tab_keys::select(&plan);
    let client_shell = plan.facts.route_options.client_shell;
    // A page can have only one import map, and server-driven views need it for their modules.
    // Their document policy also excludes the blob modules of a split.
    let uses_sdui = options.fragment.is_none() && sdui::publish::plan_uses_sdui(&plan);
    if uses_sdui && previews.separate() {
        return Err(diagnostic::invalid(
            "Server-driven views require frame-src 'none', which blocks web_previews.paths.",
            "Publish the gallery separately from the server-driven views.",
        ));
    }
    // Live readers use a per-document policy. Split regions require a separate module policy.
    let can_split = !matches!(cold_entries, ColdEntries::Full)
        && !uses_sdui
        && !client_shell
        && !plan.facts.replies.enabled();
    let cache_session = client_shell && standalone && !options.development;
    let shares_reader = plan.facts.replies.reads()
        && standalone
        && !options.development
        && (client_shell || routes.len() > 1);
    plan.facts.replies.files = shares_reader.then(Default::default);
    let full_documents =
        can_split && standalone && snapshot.is_none() && !routes::split::selected(&plan);
    let supports_regions = full_documents && !drawing::Drawings::any_surface(&plan);
    let literal_regions = supports_regions
        && routed
        && matches!(cold_entries, ColdEntries::Automatic)
        && regions::literal::admitted(&plan, &routes, census, &plan.facts.tab_keys);
    let request_regions = supports_regions
        && match cold_entries {
            ColdEntries::Automatic => regions::eligible(&plan) && regions::can_defer(&plan),
            ColdEntries::Full => false,
            ColdEntries::CompareDeferred => regions::eligible(&plan),
        };
    census.split_regions = !options.development && (request_regions || literal_regions);
    if uses_sdui {
        collected.site_head.check_screens().map_err(input_error(
            "Keep only metadata, discovery links and scripts from assets/ files",
        ))?;
    }
    let preview_script = preview_head.contains("<script").then_some(&*preview_head);
    census.map_in_head = collected.site_head.moves_map() || preview_script.is_some();
    census.sdui_document = uses_sdui && census.embed.is_none();
    let tx_split = region_tx::check_eligible(
        &plan,
        options,
        census,
        snapshot.is_some(),
        literal_regions,
        request_regions,
    ) && can_split;
    let account = admission::auth::declared(&plan);
    let split_shell = client_shell
        && standalone
        && snapshot.is_none()
        && (!options.development || census.dev_split);
    census.data_regions = (full_documents || split_shell)
        && !uses_sdui
        && (!account || client_shell)
        && drawing::Drawings::data_blockers(&plan).is_empty()
        && routed
        && !(options.development && !split_shell)
        && !(census.split_regions || tx_split || census.edit_only)
        && matches!(cold_entries, ColdEntries::Automatic)
        && regions::data_split::admitted(&plan, &routes, map);
    if cache_session && !census.data_regions && census.modules.app_sources {
        census.shell_entry = census.modules.loaders.get("app").cloned();
    }
    let publishes = standalone && !options.development && !census.edit_only;
    let release = publishes && !client_shell;
    // A required route waives the weight only where nothing splits, so no app changes splitter.
    census.weight_waived = release
        && full_documents
        && routed
        && !plan.facts.route_options.separate.is_empty()
        && !(census.split_regions || tx_split || census.data_regions)
        && !(account || height_drag::releases(&plan))
        && region_tx::only_weight(&plan);
    let tx_split = tx_split || census.weight_waived;
    census.tx_split = tx_split;
    texts::assets(&plan, census, &mut files);
    let release_single_session = tx_opt::release_single_session(&plan, options, census, tx_split);
    census.shared_region_url = census.split_regions
        && request_regions
        && !census.edit_only
        && regions::share_url(shells.len(), routes.len(), plan.routes.len());
    #[cfg(test)]
    if census.publication_work.share_by_shells {
        census.shared_region_url &= shells.len() >= 8;
    }
    census.deferred_route_hrefs = if census.shared_region_url {
        url_inputs::shared_hrefs(&plan)
    } else {
        Default::default()
    };
    census.literal_regions = literal_regions;
    plan.facts.route_options.mark_scrollers = plan.needs_scroll_marks(options.development);
    let baked_stack = census.split_regions && !regions::stack_views(&plan).is_empty();
    // Startup transports run before the document can fence a change of login.
    census.route_launch = !account && standalone && snapshot.is_none();
    #[cfg(not(test))]
    let cache = true;
    #[cfg(test)]
    let cache = !census.publication_work.disable_activation_cache;
    census.activation_cache = cache.then(Default::default);
    census.css_sheet.init_for_build(
        &plan,
        options,
        census.embed.is_some(),
        census.edit_only,
        census.paint.is_some(),
    );
    let drops_documents =
        route_documents::drops_documents(&plan, options, census, standalone, snapshot.is_some());
    if drops_documents {
        census.inspector = options.development.then(mutation::Inspector::unread);
        census.activation_cache = cache.then(activation_cache::SharedActivationCache::for_check);
    }
    let shared = route_documents::Shared {
        options,
        map,
        app,
        routes: &routes,
        shells: &shells,
        all_tabs: &plan.facts.tab_keys,
        control_mode_css: &control_mode_css,
        viewport_meta: &viewport_meta,
        preview_head: &preview_head,
        app_head: &collected.head,
        fonts: &fonts,
        title,
        pointer_local_insets,
        edit_measure,
        client_shell,
        cache_session,
        routed,
        runtime,
        base_live,
        turn_candidate,
        development_view,
        snapshot_data,
        tx_split,
        release_single_session,
        request_regions,
        literal_regions,
        baked_stack,
        control_sides,
        drops_documents,
    };
    if page_data::enabled(&plan, &shared) {
        census.own_resources();
    }
    let mut out = route_documents::Out {
        files,
        ..Default::default()
    };
    preparing.end(|| {
        [
            ("routes", plan.routes.len()),
            ("documents", routes.len()),
            ("assets", collected.fingerprints.len()),
        ]
    });
    let progress = census.jobs.progress;
    let views = phase_for(progress, "web_views", || {
        [("nodes", plan.nodes.len()), ("regions", plan.regions.len())]
    });
    let alone = route_documents::Alone {
        snapshot: snapshot.as_ref(),
        without_drawing: without_drawing.as_ref(),
        readers: &mut readers,
    };
    let threads = route_documents::threads(&plan, census, &shared, &alone);
    let projected =
        route_documents::project_first(&shared, &plan, census, threads, alone, &mut out);
    if let Err(error) = projected {
        views.end(|| [("views", census.findings.projected())]);
        return Err(error);
    }
    OpenStage::Assemble.report(options, census)?;
    route_documents::project_early(
        &shared,
        &plan,
        census,
        threads,
        snapshot.as_ref(),
        without_drawing.as_ref(),
        &mut out,
    )?;
    let route_documents::Out {
        mut files,
        statuses,
        request_keys,
        request_row_paths,
        mut tabs_by_document,
        mut document_files,
        mut mask_retries,
        route_records,
        readonly_sites,
        control_needs,
        elements,
        region_links,
        mut activations,
        mut modules,
        region_scripts,
        long_list_hints,
        tx_docs,
        colds,
        local_sites,
        ..
    } = out;
    for (idx, (selected, node)) in local_sites.into_iter().zip(plan.nodes.iter()).enumerate() {
        if !selected {
            census.unshown(&plan, exact_plan::NodesId(idx as u32), &node);
        }
    }
    census.cold_documents = colds;
    route_documents::project_again(
        &shared,
        &plan,
        census,
        snapshot.as_ref(),
        without_drawing.as_ref(),
        &mut files,
        &mut activations,
        &mut modules,
    )?;
    if let Some(readers) = &plan.facts.replies.files {
        let readers = readers.lock().unwrap();
        files.extend(
            readers
                .iter()
                .map(|(path, wasm)| (path.clone(), wasm.to_vec())),
        );
    }
    if split_shell && census.shell_codec.is_none() {
        census.data_regions = false;
    }
    if let Some(cache) = &census.activation_cache {
        cache.clear_entries();
    }
    if cache_session && census.shell_codec.is_none() {
        output::cache_session(&mut files, &activations, census.shell_entry.as_deref());
    }
    // Only projection evaluates the selection program. A split shell includes
    // fixed styles in the views and needs just the source table from here on.
    census.selections = None;
    if census.development && census.data_regions {
        census.styles.clear();
    }
    views.end(|| {
        [
            ("views", document_files.len()),
            ("activations", activations.len()),
            ("bytes", files.values().map(Vec::len).sum()),
        ]
    });
    let regions = phase_for(progress, "web_regions", || {
        [("regions", plan.regions.len())]
    });
    let document_statuses = head::apply_statuses(&mut files, statuses)
        .map_err(input_error("Restore the route table"))?;
    let mut import_map = chunk_api::ImportMap::default();
    let split = if drops_documents {
        Default::default()
    } else {
        region_tx::TxDoc::run_splits(
            &plan,
            literal_regions,
            tx_split,
            &routes,
            &region_links,
            &region_scripts,
            &tx_docs,
            (&activations, &modules),
            &plan.facts.tab_keys,
            &mut tabs_by_document,
            &mut document_files,
            &mut files,
            census,
            &mut import_map,
        )?
    };
    drop(modules);
    regions.end(|| {
        [
            ("files", files.len()),
            ("scripted", split.scripted.len()),
            ("bytes", files.values().map(Vec::len).sum()),
        ]
    });
    let document_count = document_files.len();
    let documents = phase_for(progress, "web_documents", || {
        [("documents", document_count)]
    });
    tx_lazy::maybe_wrap_documents(&plan, options, census, &document_files, &mut files);
    if publishes {
        startup_modules::request(&plan, &routes, &mut files);
    }
    // A cold shell can mount its first mask from a sibling template.
    if let Some(retry) = split.file_mask {
        for file in &split.scripted {
            let entry = mask_retries.entry(file.clone()).or_insert(retry);
            *entry = (*entry).max(retry);
        }
    }
    let mut tab_scripted = std::collections::BTreeSet::new();
    let openers = match options.fragment.is_none() && census.embed.is_none() {
        true => native_route::Openers::new(&plan, &route_records, &split),
        false => Default::default(),
    };
    let reloads = native_route::reloads(&plan, &route_records, &split, &openers);
    let start = if census.offline { offline::START } else { "" };
    for file in &document_files {
        let tabs = tabs_by_document.remove(file);
        tab_scripted.extend(tabs.is_some().then(|| file.clone()));
        if drops_documents {
            continue;
        }
        let bytes = files.get_mut(file).expect("a published document exists");
        if let Some(&retry) = mask_retries
            .get(file)
            .filter(|_| !split.stripped.contains(file))
        {
            projection::props::artwork::emit_mask_retry(retry, bytes, options.fragment.as_deref());
        }
        if let Some(script) = tabs {
            let range = import_map.get_mut(file).map(|(range, _)| range);
            tab_keys::emit(bytes, options.fragment.as_deref(), script, range);
        }
        if census.map_in_head {
            if let Some((range, _)) = import_map.remove(file) {
                collected
                    .site_head
                    .combine(bytes, range, &collected.head, preview_script)
                    .map_err(input_error("Check host.web.head"))?;
            }
        }
        if reloads.contains(file) {
            bytes.extend_from_slice(native_route::RELOAD.as_bytes());
        }
        bytes.extend_from_slice(start.as_bytes());
        if options.fragment.is_none() {
            bytes.reserve_exact(output::DOCUMENT_END.len());
            bytes.extend_from_slice(output::DOCUMENT_END.as_bytes());
        }
    }
    files.extend((census.offline).then(|| (offline::WORKER.into(), Vec::new())));
    if admission::auth::declared(&plan)
        && census.web_auth.as_ref().is_some_and(|a| a.pkce.is_some())
    {
        admission::auth::publish_client(&mut files, plan.has_kept_mutations())
            .map_err(input_error("Move the colliding route or asset"))?;
    }
    let static_route_reasons = native_route::settle_reasons(
        &plan,
        map,
        app,
        route_records,
        &split,
        &tab_scripted,
        literal_regions,
    );
    regions::record_policies(
        &plan,
        census,
        &split,
        &files,
        &import_map,
        &collected.head_sources,
    )
    .map_err(|why| refusal(diagnostic::STATIC, why, "Restore the region boot"))?;
    let reader_wasm = plan.facts.replies.reads();
    let app_worker = manifest.get("web_source_worker").is_some() && (client_shell || reader_wasm);
    let needs_reader_policy = app_worker || reader_wasm;
    if !census.edit_only && census.embed.is_none() {
        files.entry("404.html".into()).or_insert_with(|| {
            output::not_found(
                manifest,
                census.lang.as_deref().unwrap_or("en"),
                &collected.head,
            )
        });
    }
    if uses_sdui {
        let mut workers = plan.facts.modules.workers;
        workers.own |= app_worker;
        // A script of the app also runs in the default not-found page.
        let not_found = String::from("404.html");
        let scripted = collected.head_sources.active() && !document_files.contains(&not_found);
        sdui::publish::attach(
            document_files.iter().chain(scripted.then_some(&not_found)),
            [&preview_head, &collected.head],
            &mut files,
            expr::dataset::has_custom_properties(&plan),
            plan.facts.links_wasm() || reader_wasm,
            workers,
        )
        .map_err(|why| refusal(diagnostic::STATIC, why, "Restore SDUI publication"))?;
    }
    if census.agent_manifest && options.fragment.is_none() && !census.edit_only {
        agent_manifest::attach(&compiled, &mut files, &collected.fingerprints)?;
    }
    if options.development && !census.edit_only {
        let table = provenance::Provenance {
            version: 1,
            inputs_sha256: hash.clone(),
            elements,
        };
        files.insert(
            "provenance.json".into(),
            serde_json::to_vec(&table)
                .map_err(|e| refusal(diagnostic::IO, e.to_string(), "Rebuild the site"))?,
        );
    }
    if turn_candidate && snapshot.is_none() && !base_live && !census.local_turn {
        admission::admit_static(&plan, map, app, census)?;
        head::settle_hidden(&plan, census);
    }
    if standalone && !census.image_requests.is_empty() {
        assets::image_paths::check(&plan, routed, &files, &collected.refused, census);
    }
    if census.refusals.is_empty() {
        census.finish(&plan, base_live || census.local_turn, &routes, map, app)?;
    }
    let mut ranges = provenance::NodeRanges::new(map);
    let mut warnings = collected.warnings;
    for site in readonly_sites {
        warnings.push(control::readonly_diagnostic(ranges.range(site, app).ok()));
    }
    warnings.extend(type_warning);
    if census.refusals.is_empty() {
        warnings.extend(motion_warning);
        warnings.extend(routes::split::sheet_notes(&plan, map, app));
        warnings.extend(drawing::keyboard_notes(&plan, map, app));
        warnings.extend(control::style_notes(&plan, map, app));
        warnings.extend(plan.facts.worlds.shake_note());
    }
    if census.emitted_live && (options.development || routes::enabled(&plan)) {
        warnings.extend(routes::kept_values_note(&plan, map, app));
    }
    if let Some(canonical) = delivery_canonical {
        delivery::attach_prepared(canonical, &mut files);
    }
    let head_policy = collected.head_sources.active() || app_data::esm::stateless_calls(&files);
    let deployment = previews.deployment(
        manifest,
        census.dev_previews,
        needs_reader_policy || head_policy || census.regions.is_some(),
    )?;
    offline::finish(
        &mut files,
        &collected.fingerprints,
        &offline.unwrap_or_default(),
        app,
        &plan.facts.modules,
        deployment.as_ref().map(|d| d.editor.as_str()),
    )
    .map_err(input_error("Correct the list in app.json"))?;
    let files = files;
    // Include generated sidecars and assets in the final overlap check.
    let names = files
        .keys()
        .chain(assets::published(&collected.fingerprints).map(|file| &file.path));
    let paths = &plan.facts.route_options.external_paths;
    if let Some(refusal) = output::external_collision(paths, names) {
        return Err(refusal);
    }
    // A refused projection has no finished files to read.
    let route_loading = if publishes && census.refusals.is_empty() {
        // The continuation takes an app that needs the data split only when that split refuses it.
        let continued = census.split_regions && !regions::guards_need_data_split(&plan);
        let split = continued || tx_split || census.data_regions;
        let signs_in = account && !client_shell;
        let app_rules = route_loading::app_rules(census, signs_in, uses_sdui, snapshot.is_some());
        let loading = if client_shell {
            let (regions, wrote) = (census.regions.as_ref(), map.wrote_notfound());
            route_loading::shell(&plan, &files, regions, wrote, &app_rules)
        } else {
            let blocked = || route_loading::blocked(&plan, split, &app_rules);
            route_loading::read(&plan, &routes, &files, map.wrote_notfound(), blocked)
                .map_err(|why| refusal(diagnostic::STATIC, why, "Restore the route table"))?
        };
        if !census.check_only {
            route_loading::require(&plan, map, app, loading.as_ref())?;
        }
        loading
    } else {
        None
    };
    OpenStage::Publish.report(options, census)?;
    let lowering_witness =
        (!census.check_only).then(|| witness::build_witness_for_files(&compiled, &files, &hash));
    let server = (census.prepare_requests.is_some())
        .then(|| {
            request::Server::from_publication(
                &plan,
                census,
                &shared,
                &files,
                openers,
                request_keys,
                request_row_paths,
            )
            .map(Box::new)
        })
        .transpose()?;
    let head_policies = if head_policy && !census.edit_only && !uses_sdui {
        let docs = document_files
            .iter()
            .filter(|file| {
                !needs_reader_policy
                    && !census
                        .regions
                        .as_ref()
                        .is_some_and(|r| r["policies"].get(*file).is_some())
            })
            .cloned()
            .chain(
                (!document_files.contains("404.html") && files.contains_key("404.html"))
                    .then(|| "404.html".into()),
            )
            .collect::<Vec<_>>();
        // The host recognizes head directives by head_policies or web_previews.
        if docs.is_empty() && deployment.is_some() {
            None
        } else {
            Some(
                chunk_api::policies(
                    &docs,
                    &files,
                    &import_map,
                    false,
                    plan.facts.links_wasm(),
                    plan.facts.modules.workers,
                    &collected.head_sources,
                )
                .map_err(input_error("Check host.web.head in app.json"))?,
            )
        }
    } else {
        None
    };
    let reader_policies = if needs_reader_policy {
        let docs = document_files.into_iter().collect::<Vec<_>>();
        let head = &collected.head_sources;
        let rows = chunk_api::reader_policies(&docs, &files, &import_map, &plan, manifest, head)
            .map_err(|why| refusal(diagnostic::STATIC, why, "Restore the standalone reader"))?;
        // A split shell with a reader has one policy, recorded under both names.
        if let Some(regions) = &mut census.regions {
            regions["policies"] = rows.0.clone();
        }
        Some((rows.0, rows.1, reader_wasm))
    } else {
        None
    };
    let prepared = Prepared {
        server,
        previews: deployment,
        head_policies,
        permissions_policy: plan.facts.worlds.permissions_policy(),
        local_workers: plan.facts.modules.workers.own,
        regions: census.regions.clone(),
        reader_policies,
        statuses: document_statuses,
        closure: (census.emitted.iter())
            .map(|(key, classes)| (&**key, json!(classes)))
            .collect(),
        control_needs,
        static_route_reasons,
        route_loading,
        long_list_hints,
        warnings,
        layout_warnings: Vec::new(),
        files,
        plan: encoded_plan,
        assets: collected.fingerprints,
        inputs_sha256: hash,
        receipt,
        enumerated_urls,
        app_data_wasm_sha256,
        app_source_maps,
        lowering_witness,
    };
    if let (Some(edit), Some(cache)) = (edit, &mut census.dev_site) {
        cache.keep(edit, &prepared);
    }
    documents.end(|| {
        [
            ("documents", document_count),
            ("files", prepared.files.len()),
            ("bytes", prepared.files.values().map(Vec::len).sum()),
        ]
    });
    Ok(prepared)
}

#[cfg(test)]
pub(crate) mod census_tests;
#[cfg(test)]
mod derive_chain_tests;
#[cfg(test)]
pub(crate) mod expr_tests;
#[cfg(test)]
pub(crate) mod external_paths_tests;
#[cfg(test)]
mod many_routes_tests;
#[cfg(test)]
pub(crate) mod regressions_tests;
#[cfg(test)]
pub(crate) mod tests;
#[cfg(test)]
mod unbound_tests;

#[cfg(test)]
pub(crate) mod route_tests;

#[cfg(test)]
mod agent_manifest_tests;
#[cfg(test)]
mod mode_census_tests;
#[cfg(test)]
mod motion_tests;

#[cfg(test)]
mod persist_tests;
#[cfg(test)]
mod swatch_tests;
