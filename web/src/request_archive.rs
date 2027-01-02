//! The release plan and the inputs a request cannot recover from its published documents
//! (LLP 1153.004 §10). Route policies and browser-only reads are derived again at load.
use super::*;
use crate::{build_record, diagnostic, Build};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs, io::Write};

const VERSION: &str = concat!("exact-request-6/", env!("CARGO_PKG_VERSION"));

/// Publish a release with a private request server beside the output directory.
/// Pass the returned `result.request_server.sha256` to [`load_public`] through trusted
/// deployment configuration. Only the contents of `options.out` may be served.
pub fn build_public(
    options: &Build,
    recording: Option<&build_record::Recording<'_>>,
    sources: &[&str],
) -> exact_op::Envelope {
    if options.development || options.fragment.is_some() {
        return crate::usage("Use --request-server with a standalone web release");
    }
    let mut census = Census::default();
    census.prepare_requests = Some(Preparation::for_export(sources));
    crate::build_for(
        options,
        recording,
        crate::ColdEntries::Automatic,
        crate::drawing::Transport::Worker,
        crate::Measure::RawOnly,
        &mut census,
    )
}

pub(super) fn names(sources: &[&str]) -> BTreeSet<String> {
    sources.iter().map(|name| name.to_string()).collect()
}

#[derive(Serialize, Deserialize)]
pub(super) struct Pages {
    pub routes: Vec<(String, String)>,
    pub shells: BTreeSet<String>,
    pub client_shell: bool,
    pub turn_candidate: bool,
    pub control_mode_css: Vec<((String, usize), String)>,
    pub control_sides: projection::styles::Sides,
    pub title: String,
    pub app_head: String,
    pub fonts: String,
    pub viewport: String,
    pub openers: native_route::Openers,
    pub keys: BTreeMap<String, crate::tab_keys::Selection>,
    /// The documents whose scripts find each element by its component and row path.
    pub row_paths: BTreeSet<String>,
}

impl Pages {
    pub(super) fn new(
        shared: &route_documents::Shared,
        openers: native_route::Openers,
        keys: BTreeMap<String, crate::tab_keys::Selection>,
        row_paths: BTreeSet<String>,
    ) -> Result<Self, Box<Diagnostic>> {
        Ok(Self {
            routes: shared.routes.to_vec(),
            shells: shared.shells.clone(),
            client_shell: shared.client_shell,
            turn_candidate: shared.turn_candidate,
            control_mode_css: shared.control_mode_css.clone().into_iter().collect(),
            control_sides: shared.control_sides,
            title: shared.title.into(),
            app_head: shared.app_head.into(),
            fonts: shared.fonts.into(),
            viewport: shared.viewport_meta.clone()?,
            openers,
            keys,
            row_paths,
        })
    }
}

fn is_default<T: Default + PartialEq>(value: &T) -> bool {
    *value == T::default()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Archive {
    version: String,
    files: BTreeMap<String, String>,
    plan: String,
    public: BTreeSet<String>,
    pages: Pages,
    #[serde(skip)]
    places: Places,
    places_sha256: String,
    options: crate::routes::codec::Options,
    #[serde(skip_serializing_if = "Option::is_none")]
    drawings: Option<crate::drawing::Drawings>,
    app_module: crate::app_data::esm::AppModule,
    #[serde(default, skip_serializing_if = "is_default")]
    modules: crate::modules::Modules,
    #[serde(default, skip_serializing_if = "is_default")]
    motion: crate::motion::Motion,
    #[serde(default, skip_serializing_if = "is_default")]
    media: crate::media::Media,
    #[serde(skip_serializing_if = "Option::is_none")]
    kept_pictures: Option<crate::kept_pictures::KeptPictures>,
    #[serde(skip_serializing_if = "Option::is_none")]
    viewport: Option<crate::viewport_pointer::Published>,
    scheme_cookie: Option<crate::commands::SchemeCookie>,
    show_shortcuts: bool,
    fonts: bool,
    icons: BTreeSet<String>,
    atom_texts: BTreeSet<usize>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    handle_sites: BTreeSet<usize>,
    field_press: bool,
    frame_sizing: crate::preview::FrameSizing,
    asset_urls: BTreeMap<String, String>,
    asset_dims: BTreeMap<String, (u32, u32)>,
    templates: BTreeMap<String, projection::props::artwork::Symbol>,
    data_symbols: bool,
    classes: Vec<(String, String)>,
    control_paint: BTreeMap<usize, String>,
    control_aliases: BTreeMap<usize, usize>,
    scheme: String,
    lang: Option<String>,
    app_id: Option<String>,
    origin: Option<String>,
    shortcuts: Option<crate::shortcuts::Policy>,
    mounted_refs: bool,
    data_regions: bool,
    tx_split: bool,
    release_single_session: bool,
    route_launch: bool,
    mixed: bool,
    keeps_early: bool,
}

impl Server {
    // Source preparation can report a refusal on the individual request. A deployment
    // must discover a mismatched document before it starts serving any of the routes.
    fn check_documents(&self) -> Result<(), String> {
        if self.policies.is_empty() {
            return Err(
                "A request server needs a render=request route. Serve render=cached pages from the publication.".into(),
            );
        }
        for route in self.policies.keys() {
            match self.interactive.get(route) {
                Some((Policy::Shell, _)) | Some((Policy::Render(..), Some(_))) => {}
                Some((Policy::Refuse(why), _)) => return Err(why.why.clone()),
                _ => return Err("Missing request document. Rebuild the publication.".into()),
            }
        }
        Ok(())
    }

    pub(crate) fn archive(
        self,
        census: &Census,
        plan: &[u8],
    ) -> Result<Box<Archive>, Box<Diagnostic>> {
        use crate::{live_replies::Replies, plan::Facts};

        // The worker snapshots also contain caches and browser output. Destructure them
        // exhaustively so a new field needs a decision here before a release can ship.
        macro_rules! inputs {
            ($ty:ident { $($input:ident),* } omit { $($other:ident),* } tests { $($test:ident),* }) => {
                $ty {
                    $($input,)*
                    $($other: _,)*
                    $(#[cfg(test)] $test: _,)*
                }
            };
        }

        let inputs!(Facts {
            replies, drawings, app_module, kept_pictures, release_single_session
        } omit {
            // Shared with the census or already captured by the server and its pages.
            worlds, tooltips, mounted_refs, shortcuts, modules, motion, media, tab_keys,
            route_options, app_id, asset_dims, asset_urls, templates, data_symbols,
            // Inactive for a standalone release.
            development, test_hooks, embedded_faces,
            // Recomputed from the plan and the view, or used only to emit browser code.
            anchor_rows, early_input, early_presses, command_key, window_slots,
            app_mutations, web_tools, id_declarations, id_lookups, svg_definitions, grouped_parts,
            argument_proofs, dialog_copies, part_rules, custom_properties, split_custom_writer,
            slider_css, materials, dialog_row_ids, dialog_row_handlers,
            scoped_dialog, unscoped_dialog, action_clock, focus_paths, wall_fields,
            option_lines, formats, adoption, viewport_bake, derive_cache, styles,
            snapshot_index, shapes, live_rows, shares_list_budget, expr_helpers, expr_finite,
            list_maximum, shared_readers, scalar_decoder, array_decoder, flat_view, open_row_edits, index_reads,
            parent_keys, kept_site, outer_item_reads, route_inputs, view_each, multiple_lists,
            inline_arms, each_prefix, indexed_lists, viewport_lists, compared_rows,
            display_rows, filtered_rows, range_selection, mapped_range, fixed_buttons,
            range_prior, filtered_text, covered_regions, route_blur, leaving, cache_journal,
            binding_only, member_collection, local_rows, member_version, visit_resource_inputs,
            binding_instances, own_instances, leaf_slots, leaf_row_slots, binding_graph,
            keeps_records, passive_lists, hatch_bindings, derive_functions, shared_derives,
            shared_fns, shared_lists, printed_fns, component_derives, action_functions, view, name_guards,
            route_handlers, excluded_def_arms, route_arms, late_popovers, undrawn_routes,
            route_selections, cold_region, route_href, fragment_href, route_encode,
            embed_non_doc, href_writes, reached, local_slots, conditional_mutations, writable,
            changing_slots, delayed_slots, length_stops, color_literals, fixed_values, bodies,
            scalar_derives, slot_reads, derive_checks, validation_writes, guarded,
            artwork_guarded, finite_writes, effects, commands, controlled, direct_form,
            login_forms, scalar_fallback, mouse_record, mouse_offsets, derive_transaction,
            dynamic_setter, changing_mode, mode_literals, mode_tuples, window_pins,
            list_windows, window_regions, outlet_key, ink_boundaries, local_actions,
            mounted_turn, live_length, dead_length_arms, height_drag, disabled_fieldsets,
            has_press_haptic, emitted_press_haptic, transition_css, local_insets,
            container_units, action_bodies, multiple_handlers, transactional, keyed_resources,
            input_gates, bound_split, split_navigation, joined, keyed_stack, keys_match,
            has_tabpanel, page_in_flow, pane_frames, covering_css, route_ops, scroll_retention,
            indexed, url_input, viewport_reads, wake_door, tx_split, shared_templates, variable_address,
            scroll_keys, keeps_static, tx_constant_derives, image_sources, live_images
        } tests {
            inline_finite_conditions_seed, route_index_work, scan_route_patterns,
            publication_work
        }) = (self.recipe.facts)();
        let inputs!(Census {
            prepare_requests, worlds, tooltips, shortcuts, modules, motion, media, frame_sizing,
            split_regions, tx_split, sdui_document, data_regions, keeps_early, route_launch,
            app_id, mounted_refs, webpage_origin, scheme_cookie, css_sheet, mixed
        } omit {
            // Already captured by the server and its pages.
            title, lang, pointer, edit_scheme, control_paint, control_aliases, tab_keys,
            // The published scripts own storage, binding code and split loaders.
            settings, restored, length_stops, literal_regions, shell_entry, shared_region_url,
            deferred_route_hrefs,
            // Inactive for a standalone release or refused by admission.
            agent_manifest, test_hooks, development, session_selection, web_auth, embed,
            fragment, uniform,
            // Compiler state, per-view outputs and flags set by the request renderer.
            compile_session, offline, test_plan, drawings, surfaces, press_rules,
            layout_defaults, editable_button_layout, input, shared_buttons, view_functions,
            view_outlet, emitted_component_defs, preemitted_arms, member_tables,
            region_view_code, row_markup, row_tables, covered, events_multiple, list_windows,
            activation_cache, regions, weight_waived, map_in_head, dev_split, kept_split,
            shell_codec, cooperative_boot, cold_documents, shared_log, own_scripts,
            route_targets, route_selectors, region_template, defer_art, defer_route_links,
            boots, defer_cover, markup_only, request_placement, answered, pattern_cover,
            emitted_live, local_turn, image_requests, refusals, refused, refused_before, findings, native, fragment_mode, sites,
            selections, inspector, inspector_documents, styles, root_height, local_insets,
            sides, unreachable_destructive, mounted_shadows, literal_window, css_sheet_used,
            inline_ground, mode_css, ink_order, mode_children, edit_mode_css, edit_sheets,
            paired_documents, edit_only, check_only, unpublished, dev_previews, jobs, outer_fit,
            keep_omitted_style_reader, edit_environment, shadow_edit, paint, edit_scripts,
            asset_cache, app_bundle, app_code, dev_site, scripted, expected, emitted_handlers,
            emitted, document_handlers, taken_scripts
        } tests {
            publication_work, scan_route_patterns, asset_work, omit, first_expression_refusal,
            omitted_records, seed_release_omissions, route_cases
        }) = census;
        let refuse = |why: &str| {
            diagnostic::unsupported(why, "Serve the published page without --request-server")
        };
        if *split_regions {
            return Err(refuse(
                "Deferred scalar regions have no reads to answer on a render=request route",
            ));
        }
        let unsupported = [
            (replies.has_streams(), "event streams"),
            (!replies.sites.is_empty(), "live Markdown"),
            (*sdui_document, "server-driven surfaces"),
            (worlds.enabled(), "game surfaces"),
        ];
        for (present, feature) in unsupported {
            if present {
                return Err(refuse(&format!("--request-server cannot export {feature}")));
            }
        }
        self.check_documents().map_err(|why| refuse(&why))?;
        if !self.interactive.values().any(|(_, shell)| shell.is_some()) {
            return Err(refuse(
                "No render=request route can take an answer from the server",
            ));
        }
        let inputs!(Replies {
            fonts, icons, field_press, atom_texts, handle_sites
        } omit {
            // Route policies exclude editors. The archive excludes live readers and streams.
            live, editor, styled, atoms, markdown_editor, sites, reader_inputs,
            sends, streams, files
        } tests {}) = replies;
        let contract::TooltipSettings {
            show_shortcuts,
            // The published tooltip script owns placement and timing.
            placement: _,
            viewport_inset: _,
            focus_delay_ms: _,
            hover_delay_ms: _,
            pointer_center_max_width: _,
            follow_on_resize: _,
            ignore_drags: _,
            dismiss_on_background_move: _,
            dismiss_on_keydown: _,
        } = tooltips;
        Ok(Box::new(Archive {
            version: VERSION.into(),
            files: BTreeMap::new(),
            plan: STANDARD.encode(plan),
            public: prepare_requests
                .as_ref()
                .expect("request preparation selected")
                .public
                .clone(),
            pages: self.pages,
            places: self.places,
            places_sha256: String::new(),
            options: self.options,
            drawings: drawings.enabled().then_some(drawings),
            app_module,
            modules: modules.clone(),
            motion: motion.clone(),
            media: media.clone(),
            kept_pictures: kept_pictures.map(Arc::unwrap_or_clone),
            viewport: self.pointer.published(),
            scheme_cookie: scheme_cookie.clone(),
            show_shortcuts: *show_shortcuts,
            fonts,
            icons,
            atom_texts,
            handle_sites,
            field_press,
            frame_sizing: frame_sizing.clone(),
            asset_urls: Arc::unwrap_or_clone(self.asset_urls),
            asset_dims: Arc::unwrap_or_clone(self.asset_dims),
            templates: Arc::unwrap_or_clone(self.templates),
            data_symbols: self.data_symbols,
            classes: css_sheet
                .classes()
                .map(|(name, css)| (name, css.to_string()))
                .collect(),
            control_paint: self.control_paint,
            control_aliases: self.control_aliases,
            scheme: self.scheme.into(),
            lang: self.lang,
            app_id: app_id.clone(),
            origin: webpage_origin.clone(),
            shortcuts: shortcuts.clone(),
            mounted_refs: *mounted_refs,
            data_regions: *data_regions,
            tx_split: *tx_split,
            release_single_session,
            route_launch: *route_launch,
            mixed: *mixed,
            keeps_early: *keeps_early,
        }))
    }
}

pub(crate) struct Staged {
    file: tempfile::TempPath,
    places: tempfile::TempPath,
    path: String,
    sha256: String,
}

impl Staged {
    pub(crate) fn publish(mut self, outcome: &mut exact_op::Outcome) {
        self.file.disable_cleanup(true);
        self.places.disable_cleanup(true);
        outcome.text += &format!("\nPrivate source locations {}", self.places.display());
        outcome.text += &format!(
            "\nPrivate request server {}\nSHA-256 {}",
            self.path, self.sha256
        );
        outcome.result["request_server"] =
            json!({"path": self.path, "sha256": self.sha256, "places": self.places.to_path_buf()});
    }
}

impl Archive {
    pub(crate) fn stage(
        mut self: Box<Self>,
        parent: &Path,
        digests: &BTreeMap<String, String>,
        files: &BTreeMap<String, Vec<u8>>,
    ) -> Result<Staged, Box<Diagnostic>> {
        self.files.clone_from(digests);
        let mut write = || -> io::Result<_> {
            let locations = serde_json::to_vec(&self.places)?;
            self.places_sha256 = digest(&locations);
            let bytes = serde_json::to_vec(&self)?;
            // Each build owns its file until the site is published. Identical releases can overlap.
            let mut temp = tempfile::Builder::new()
                .prefix("exact-request-")
                .suffix(".json")
                .tempfile_in(parent)?;
            let path = temp
                .path()
                .to_str()
                .ok_or_else(|| io::Error::other("the private file path is not UTF-8"))?
                .to_owned();
            let mut places = tempfile::Builder::new()
                .prefix(temp.path().file_stem().unwrap())
                .rand_bytes(0)
                .suffix(".places")
                .tempfile_in(parent)?;
            places.write_all(&locations)?;
            temp.write_all(&bytes)?;
            Ok(Staged {
                file: temp.into_temp_path(),
                places: places.into_temp_path(),
                path,
                sha256: digest(&bytes),
            })
        };
        let staged = write().map_err(|e| {
            diagnostic::refusal(
                diagnostic::IO,
                format!("Cannot write the private request server: {e}"),
                "Choose a UTF-8 output path with a writable parent",
            )
        })?;
        let public = std::mem::take(&mut self.public);
        drop(self);
        // Reopen the private file before either part is published. The publisher already
        // has the documents and every file's digest, including large media.
        let verify = || {
            let archive = read_archive(&staged.file, &staged.sha256)?;
            if archive.files != *digests || archive.public != public {
                return Err("The private request server lost files or public sources".into());
            }
            let config = Preparation {
                public,
                origin: None,
                export: true,
            };
            restore(archive, files, config)
        };
        verify().map_err(|why| {
            diagnostic::unsupported(why, "Serve the published page without --request-server")
        })?;
        Ok(staged)
    }
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

/// Open a release without application sources. Pin `sha256` independently from the two
/// artifacts. The host may answer a subset of the sources named at build time.
pub fn load_public(
    directory: &Path,
    private: &Path,
    sha256: &str,
    sources: &[&str],
) -> Result<Server, String> {
    load(directory, private, sha256, sources, None)
}

/// Like [load_public], with the serving origin from trusted deployment configuration.
/// Never derive the origin from request headers.
pub fn load_public_at(
    directory: &Path,
    private: &Path,
    sha256: &str,
    sources: &[&str],
    origin: &str,
) -> Result<Server, String> {
    let origin = serving_origin(origin).ok_or(ORIGIN_USAGE)?;
    load(directory, private, sha256, sources, Some(origin))
}

fn load(
    directory: &Path,
    private: &Path,
    sha256: &str,
    sources: &[&str],
    origin: Option<String>,
) -> Result<Server, String> {
    let mut archive = read_archive(private, sha256)?;
    let public = names(sources);
    if let Some(name) = public.difference(&archive.public).next() {
        return Err(format!(
            "The build did not allow {name}() as a public source. Remove it from the host's list."
        ));
    }
    let files = publication(directory, std::mem::take(&mut archive.files))?;
    let config = Preparation {
        public,
        origin,
        export: false,
    };
    restore(archive, &files, config)
}

fn read_archive(private: &Path, sha256: &str) -> Result<Archive, String> {
    let bytes =
        fs::read(private).map_err(|e| format!("Cannot read the private request server: {e}"))?;
    if digest(&bytes) != sha256 {
        return Err(
            "The private request server changed. Restore the file with the build's SHA-256.".into(),
        );
    }
    let mut archive: Archive = serde_json::from_slice(&bytes)
        .map_err(|_| "Invalid request server. Rebuild it with this version of Exact.")?;
    if archive.version != VERSION {
        return Err(
            "The request server belongs to another version of Exact. Rebuild it with this version."
                .into(),
        );
    }
    archive.places.external = Some((
        private.with_extension("places"),
        archive.places_sha256.clone(),
    ));
    Ok(archive)
}

pub(super) fn read_places(path: &Path, pin: &str) -> Option<Places> {
    let bytes = fs::read(path).ok()?;
    if digest(&bytes) != pin {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn restore(
    archive: Archive,
    files: &BTreeMap<String, Vec<u8>>,
    config: Preparation,
) -> Result<Server, String> {
    contract_lower::cx::link_style_grammars();
    let bytes = STANDARD
        .decode(archive.plan)
        .map_err(|_| "Invalid request plan encoding")?;
    let raw = exact_plan::Plan::decode(&bytes).map_err(|e| format!("Invalid request plan: {e}"))?;
    let cache = crate::plan::RouterCache::default();
    let mut plan = Plan::new(&raw);
    plan.router_cache = Some(&cache);
    let mut census = Census::default();
    census.prepare_requests = Some(Box::new(config));
    census.title = archive.pages.title.clone();
    census.lang = archive.lang;
    census.edit_scheme = match archive.scheme.as_str() {
        "light" => "light",
        "dark" => "dark",
        "light dark" => "light dark",
        _ => return Err("Invalid color scheme in the request server".into()),
    };
    census.drawings = archive.drawings.unwrap_or_default();
    census.modules = archive.modules;
    census.motion = archive.motion;
    census.media = archive.media;
    census.pointer = archive
        .viewport
        .map(|s| s.sheet())
        .transpose()?
        .unwrap_or_default();
    census.scheme_cookie = archive.scheme_cookie;
    census.tooltips.show_shortcuts = archive.show_shortcuts;
    census.frame_sizing = archive.frame_sizing;
    census.app_id = archive.app_id;
    census.webpage_origin = archive.origin;
    census.control_paint = archive.control_paint;
    census.control_aliases = archive.control_aliases;
    census.shortcuts = archive.shortcuts;
    census.mounted_refs = archive.mounted_refs;
    census.data_regions = archive.data_regions;
    census.tx_split = archive.tx_split;
    census.route_launch = archive.route_launch;
    census.mixed = archive.mixed;
    census.keeps_early = archive.keeps_early;
    let classes: Vec<_> = archive
        .classes
        .into_iter()
        .map(|(name, css)| (name, css.into()))
        .collect();
    census.css_sheet = crate::css_sheet::Sheet::of(&classes);
    plan.facts.app_id = census.app_id.clone();
    plan.facts.drawings = census.drawings.clone();
    plan.facts.modules = census.modules.clone();
    plan.facts.app_module = archive.app_module;
    plan.facts.kept_pictures = archive.kept_pictures.map(Arc::new);
    plan.facts.replies.fonts = archive.fonts;
    plan.facts.replies.icons = archive.icons;
    plan.facts.replies.atom_texts = archive.atom_texts;
    plan.facts.replies.handle_sites = archive.handle_sites;
    plan.facts.replies.field_press = archive.field_press;
    plan.facts.motion = census.motion.clone();
    plan.facts.media = census.media.clone();
    plan.facts.route_options = archive.options;
    plan.facts.asset_urls = archive.asset_urls.into();
    plan.facts.asset_dims = archive.asset_dims.into();
    plan.facts.templates = archive.templates.into();
    plan.facts.data_symbols = archive.data_symbols;
    plan.facts.shortcuts = census.shortcuts.clone();
    plan.facts.mounted_refs = census.mounted_refs;
    plan.facts.release_single_session = archive.release_single_session;
    let (pages, places) = (archive.pages, archive.places);
    let server =
        Server::from_pages(&plan, &census, pages, places, files, true).map_err(|d| d.message)?;
    server.check_documents()?;
    Ok(server)
}

/// Read names from the directory. No path in the private file is opened.
fn publication(
    directory: &Path,
    mut expected: BTreeMap<String, String>,
) -> Result<BTreeMap<String, Vec<u8>>, String> {
    let mut files = BTreeMap::new();
    let mut dirs = vec![(directory.to_owned(), String::new())];
    let read = |e: io::Error| format!("Cannot read the publication: {e}");
    while let Some((dir, prefix)) = dirs.pop() {
        for entry in fs::read_dir(dir).map_err(read)? {
            let entry = entry.map_err(read)?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "Invalid publication filename")?;
            let name = format!("{prefix}{name}");
            let kind = entry.file_type().map_err(read)?;
            if kind.is_dir() {
                dirs.push((entry.path(), format!("{name}/")));
                continue;
            }
            let Some(hash) = expected.remove(&name).filter(|_| kind.is_file()) else {
                return Err(format!("Unexpected file {name}. Use the publication that belongs to this request server."));
            };
            let actual = if name.ends_with(".html") || name.ends_with(".js") {
                let bytes = fs::read(entry.path()).map_err(read)?;
                let actual = digest(&bytes);
                files.insert(name.clone(), bytes);
                actual
            } else {
                let mut input = fs::File::open(entry.path()).map_err(read)?;
                let mut hash = Sha256::new();
                io::copy(&mut input, &mut hash).map_err(read)?;
                format!("{:x}", hash.finalize())
            };
            if actual != hash {
                return Err(format!("{name} changed or belongs to another publication. Restore the files from this build."));
            }
        }
    }
    if let Some((name, _)) = expected.first_key_value() {
        return Err(format!(
            "The publication is missing {name}. Restore the files from this build."
        ));
    }
    Ok(files)
}
