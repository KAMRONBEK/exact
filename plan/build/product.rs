//! The wire reader and admission catalog must agree about which tables exist.
#[path = "../src/code_links.rs"]
#[allow(dead_code)] // The engine reads the rest.
pub mod code_links;

#[allow(dead_code)] // Only the plan crate reads every field.
pub struct Selection {
    pub flat: bool,
    pub url: bool,
    pub digest: bool,
    pub normalize: bool,
    pub locale: bool,
    pub display_names: bool,
    pub page: bool,
    pub field_defaults: bool,
    pub functions: bool,
    pub live: bool,
    pub rereads: bool,
    pub shared_answers: bool,
    pub shared_derives: bool,
    pub zones: bool,
    pub timeouts: bool,
    pub scalars: bool,
    pub dates: bool,
    pub route_results: bool,
    pub send_keys: bool,
    pub dials: bool,
    /// No archive has it: a prebuilt session serves Apple, which refuses these colours.
    pub surface_colors: bool,
    pub restoration_state: bool,
    pub skipped_lists: bool,
    pub kept_mutations: bool,
    pub fenced_sends: bool,
    pub code_shapes: bool,
}

impl Selection {
    /// What a fixed product links, read from its generated core links.
    pub fn fixed(links: &str) -> Self {
        Self {
            flat: links.starts_with(code_links::header(false)),
            url: !links.contains(code_links::NO_URL),
            digest: !links.contains(code_links::NO_DIGEST),
            locale: !links.contains(code_links::NO_LOCALE),
            display_names: !links.contains(code_links::NO_DISPLAY_NAMES),
            normalize: !links.contains(code_links::NO_NORMALIZE),
            page: links.contains(".with_page()"),
            field_defaults: links.contains(code_links::FIELD_DEFAULTS),
            functions: links.contains(code_links::FUNCTIONS),
            live: links.contains(code_links::LIVE_READS),
            rereads: links.contains(code_links::REREADS),
            shared_answers: links.contains(code_links::SHARED_ANSWERS),
            shared_derives: code_links::shares_derives(links),
            scalars: links.contains("op::count_scalars")
                || links.contains("lower: exact_core_eval::lower"),
            zones: links.contains("calls::utc_offset_at")
                || links.contains("calls::timestamp_at")
                || links.contains("lower: exact_core_eval::lower"),
            timeouts: links.contains(code_links::TIMEOUTS),
            dates: links.contains(code_links::DATE_STYLES),
            route_results: links.contains(code_links::ROUTE_RESULTS),
            send_keys: links.contains(code_links::SEND_KEYS),
            dials: links.contains(code_links::DIALS),
            surface_colors: links.contains(code_links::SURFACE_COLORS),
            restoration_state: links.contains(code_links::RESTORATION_STATE),
            skipped_lists: links.contains(code_links::SKIPPED_LISTS),
            fenced_sends: links.contains(code_links::FENCED_SENDS),
            kept_mutations: links.contains(code_links::KEPT_MUTATIONS),
            code_shapes: links.contains(code_links::CODE_SHAPES),
        }
    }
}

pub fn selected(plan: &str) -> Selection {
    println!("cargo:rustc-check-cfg=cfg(exact_ibex_raw_only)");
    let selection = readers(plan);
    println!("cargo:rustc-check-cfg=cfg(exact_fenced_sends)");
    if selection.fenced_sends && std::env::var_os("CARGO_CFG_EXACT_CORE_NO_STD").is_none() {
        println!("cargo:rustc-cfg=exact_fenced_sends");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_field_defaults)");
    if selection.field_defaults {
        println!("cargo:rustc-cfg=exact_field_defaults");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_functions)");
    if selection.functions {
        println!("cargo:rustc-cfg=exact_functions");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_live_reads)");
    if selection.live {
        println!("cargo:rustc-cfg=exact_live_reads");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_rereads)");
    if selection.rereads {
        println!("cargo:rustc-cfg=exact_rereads");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_shared_answers)");
    if selection.shared_answers {
        println!("cargo:rustc-cfg=exact_shared_answers");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_shared_derives)");
    if selection.shared_derives {
        println!("cargo:rustc-cfg=exact_shared_derives");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_count_scalars)");
    if selection.scalars {
        println!("cargo:rustc-cfg=exact_count_scalars");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_time_zones)");
    if selection.zones {
        println!("cargo:rustc-cfg=exact_time_zones");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_timeouts)");
    if selection.timeouts {
        println!("cargo:rustc-cfg=exact_timeouts");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_route_results)");
    if selection.route_results {
        println!("cargo:rustc-cfg=exact_route_results");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_send_keys)");
    if selection.send_keys {
        println!("cargo:rustc-cfg=exact_send_keys");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_dials)");
    if selection.dials {
        println!("cargo:rustc-cfg=exact_dials");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_surface_colors)");
    println!("cargo:rustc-check-cfg=cfg(exact_restoration_state)");
    if selection.restoration_state {
        println!("cargo:rustc-cfg=exact_restoration_state");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_skipped_lists)");
    if selection.skipped_lists {
        println!("cargo:rustc-cfg=exact_skipped_lists");
    }
    println!("cargo:rustc-check-cfg=cfg(exact_kept_mutations)");
    if selection.kept_mutations {
        println!("cargo:rustc-cfg=exact_kept_mutations");
    }
    // Shapes are read in parts, as pages are.
    println!("cargo:rustc-check-cfg=cfg(exact_code_shapes)");
    if selection.code_shapes && !selection.flat {
        println!("cargo:rustc-cfg=exact_code_shapes");
    }
    if selection.surface_colors {
        println!("cargo:rustc-cfg=exact_surface_colors");
    }
    selection
}

fn readers(plan: &str) -> Selection {
    use code_links::Archive;
    let whole = |code: Archive, zones| Selection {
        flat: !code.paged,
        url: true,
        digest: true,
        normalize: true,
        locale: true,
        display_names: true,
        page: true,
        field_defaults: code.defaults,
        functions: code.functions,
        live: code.live,
        rereads: code.rereads,
        shared_answers: code.shared_answers,
        shared_derives: code.shared_derives,
        zones,
        timeouts: code.timeouts,
        scalars: code.scalars,
        dates: code.dates,
        route_results: code.route_results,
        send_keys: code.send_keys,
        skipped_lists: code.skipped_lists,
        code_shapes: code.code_shapes,
        dials: code.dials,
        surface_colors: false,
        restoration_state: std::env::var_os("CARGO_CFG_EXACT_RESTORATION_STATE").is_some(),
        fenced_sends: code.fenced_sends,
        kept_mutations: std::env::var_os("CARGO_CFG_EXACT_KEPT_MUTATIONS").is_some(),
    };
    println!("cargo:rerun-if-env-changed=EXACT_ORIGIN_CODE");
    println!("cargo:rerun-if-env-changed=EXACT_CORE_LINKS");
    println!("cargo:rerun-if-changed={plan}/src/code_links.rs");
    println!("cargo:rerun-if-changed={plan}/build/product.rs");
    if let Ok(storage) = std::env::var("EXACT_ORIGIN_CODE") {
        let code =
            Archive::parse(&storage).expect("regenerate the archive with flat or paged code");
        return whole(code, true);
    }
    let Some(path) = std::env::var_os("EXACT_CORE_LINKS") else {
        let defaults = std::env::var_os("CARGO_CFG_EXACT_NO_FIELD_DEFAULTS").is_none();
        let functions = std::env::var_os("CARGO_CFG_EXACT_NO_FUNCTIONS").is_none();
        let live = std::env::var_os("CARGO_CFG_EXACT_NO_LIVE_READS").is_none();
        let rereads = std::env::var_os("CARGO_CFG_EXACT_NO_REREADS").is_none();
        let shared_answers = std::env::var_os("CARGO_CFG_EXACT_NO_SHARED_ANSWERS").is_none();
        let timeouts = std::env::var_os("CARGO_CFG_EXACT_NO_TIMEOUTS").is_none();
        let scalars = std::env::var_os("CARGO_CFG_EXACT_NO_COUNT_SCALARS").is_none();
        let dates = std::env::var_os("CARGO_CFG_EXACT_NO_DATE_STYLES").is_none();
        let general = std::env::var_os("CARGO_CFG_EXACT_TEXT_ROOT").is_none();
        let route_results =
            general && std::env::var_os("CARGO_CFG_EXACT_NO_ROUTE_RESULTS").is_none();
        let send_keys = general && std::env::var_os("CARGO_CFG_EXACT_NO_SEND_KEYS").is_none();
        let skipped_lists =
            general && std::env::var_os("CARGO_CFG_EXACT_NO_SKIPPED_LISTS").is_none();
        let code_shapes = general && std::env::var_os("CARGO_CFG_EXACT_NO_CODE_SHAPES").is_none();
        let code = Archive {
            paged: true,
            resource_pages: true,
            defaults,
            functions,
            live,
            rereads,
            timeouts,
            scalars,
            dates,
            full_dates: dates,
            file_sizes: true,
            first_day: true,
            locale_choice: true,
            route_results,
            shared_answers,
            send_keys,
            skipped_lists,
            code_shapes,
            shared_derives: true,
            run_room: true,
            font_leading: true,
            text_language: true,
            text_size_limit: true,
            decoration_ink: true,
            numerals: true,
            accent_roles: true,
            theme_modes: true,
            confirm_leave: general,
            visit_visible: general,
            visit_status: general,
            swipe_groups: general,
            pointer_capture: general,
            action_calls: general,
            bottom_bar: general,
            fenced_sends: general,
            inline_flex: general,
            dials: general,
        };
        return Selection {
            surface_colors: general,
            kept_mutations: general
                && (std::env::var_os("CARGO_CFG_EXACT_CORE_PRODUCT").is_none()
                    || std::env::var_os("CARGO_CFG_EXACT_CORE_DYNAMIC").is_some()
                    || std::env::var_os("CARGO_CFG_EXACT_KEPT_MUTATIONS").is_some()),
            restoration_state: general
                && (std::env::var_os("CARGO_CFG_EXACT_CORE_PRODUCT").is_none()
                    || std::env::var_os("CARGO_CFG_EXACT_CORE_DYNAMIC").is_some()
                    || std::env::var_os("CARGO_CFG_EXACT_RESTORATION_STATE").is_some()),
            ..whole(code, general)
        };
    };
    let path = std::path::Path::new(&path);
    println!("cargo:rerun-if-changed={}", path.display());
    let links = std::fs::read_to_string(path).expect("read the generated core links");
    if links.contains(code_links::NO_STATELESS_PROFILE) {
        println!("cargo:rustc-cfg=exact_ibex_raw_only");
    }
    Selection::fixed(&links)
}

/// Set `flag` when the product's links or its archive have `marker`. A build without either
/// serves every plan, except the session of one fixed literal, which declares no marked feature.
#[allow(dead_code)]
pub fn marked(flag: &str, marker: &str) -> bool {
    println!("cargo:rerun-if-env-changed=EXACT_ORIGIN_CODE");
    println!("cargo:rerun-if-env-changed=EXACT_CORE_LINKS");
    println!("cargo:rustc-check-cfg=cfg({flag})");
    let enabled = if let Some(path) = std::env::var_os("EXACT_CORE_LINKS") {
        let path = std::path::Path::new(&path);
        println!("cargo:rerun-if-changed={}", path.display());
        let links = std::fs::read_to_string(path).expect("read the generated core links");
        links.contains(marker)
    } else if std::env::var_os("CARGO_CFG_EXACT_TEXT_ROOT").is_some() {
        false
    } else {
        std::env::var("EXACT_ORIGIN_CODE")
            .ok()
            .and_then(|code| code_links::Archive::parse(&code))
            .is_none_or(|archive| archive.links(marker))
    };
    if enabled {
        println!("cargo:rustc-cfg={flag}");
    }
    enabled
}

/// A plan with `position="fixed"` needs the standard library.
#[allow(dead_code)]
pub fn fixed_boxes() {
    println!("cargo:rustc-check-cfg=cfg(exact_fixed_boxes)");
    if std::env::var_os("CARGO_CFG_EXACT_CORE_NO_STD").is_none() {
        marked("exact_fixed_boxes", code_links::FIXED_BOXES);
    }
}

/// The cascade and the admission table must select the same properties.
#[allow(dead_code)]
pub fn style_readers() -> [bool; 9] {
    [
        marked("exact_inline_sides", code_links::INLINE_SIDES),
        marked("exact_grid_rows", code_links::GRID_ROWS),
        marked("exact_item_order", code_links::ITEM_ORDER),
        marked("exact_text_fit", code_links::TEXT_FIT),
        marked("exact_face_options", code_links::FACE_OPTIONS),
        marked("exact_text_limit", code_links::TEXT_SIZE_LIMIT),
        marked("exact_numerals", code_links::NUMERALS),
        marked("exact_decoration_ink", code_links::DECORATION_INK),
        marked("exact_view_that_fits", code_links::VIEW_THAT_FITS),
    ]
}
