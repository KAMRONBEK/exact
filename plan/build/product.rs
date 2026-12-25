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
    pub page: bool,
    pub field_defaults: bool,
    pub functions: bool,
    pub live: bool,
    pub rereads: bool,
    pub shared_derives: bool,
    pub zones: bool,
    pub timeouts: bool,
    pub scalars: bool,
    pub dates: bool,
    pub send_keys: bool,
}

impl Selection {
    /// What a fixed product links, read from its generated core links.
    pub fn fixed(links: &str) -> Self {
        Self {
            flat: links.starts_with(code_links::header(false)),
            url: !links.contains(code_links::NO_URL),
            digest: !links.contains(code_links::NO_DIGEST),
            normalize: !links.contains(code_links::NO_NORMALIZE),
            page: links.contains(".with_page()"),
            field_defaults: links.contains(code_links::FIELD_DEFAULTS),
            functions: links.contains(code_links::FUNCTIONS),
            live: links.contains(code_links::LIVE_READS),
            rereads: links.contains(code_links::REREADS),
            shared_derives: code_links::shares_derives(links),
            scalars: links.contains("op::count_scalars")
                || links.contains("lower: exact_core_eval::lower"),
            zones: links.contains("calls::utc_offset_at")
                || links.contains("lower: exact_core_eval::lower"),
            timeouts: links.contains(code_links::TIMEOUTS),
            dates: links.contains(code_links::DATE_STYLES),
            send_keys: links.contains(code_links::SEND_KEYS),
        }
    }
}

pub fn selected(plan: &str) -> Selection {
    println!("cargo:rustc-check-cfg=cfg(exact_ibex_raw_only)");
    let selection = readers(plan);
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
    println!("cargo:rustc-check-cfg=cfg(exact_send_keys)");
    if selection.send_keys {
        println!("cargo:rustc-cfg=exact_send_keys");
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
        page: true,
        field_defaults: code.defaults,
        functions: code.functions,
        live: code.live,
        rereads: code.rereads,
        shared_derives: code.shared_derives,
        zones,
        timeouts: code.timeouts,
        scalars: code.scalars,
        dates: code.dates,
        send_keys: false,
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
        // Hello emits its links in the final crate, after its plan dependencies build.
        if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("android") {
            println!("cargo:rerun-if-env-changed=EXACT_ANDROID_PLAN");
            if std::env::var_os("EXACT_ANDROID_PLAN").is_some() {
                return whole(
                    Archive {
                        paged: true,
                        ..Default::default()
                    },
                    false,
                );
            }
        }
        let defaults = std::env::var_os("CARGO_CFG_EXACT_NO_FIELD_DEFAULTS").is_none();
        let functions = std::env::var_os("CARGO_CFG_EXACT_NO_FUNCTIONS").is_none();
        let live = std::env::var_os("CARGO_CFG_EXACT_NO_LIVE_READS").is_none();
        let rereads = std::env::var_os("CARGO_CFG_EXACT_NO_REREADS").is_none();
        let timeouts = std::env::var_os("CARGO_CFG_EXACT_NO_TIMEOUTS").is_none();
        let scalars = std::env::var_os("CARGO_CFG_EXACT_NO_COUNT_SCALARS").is_none();
        let dates = std::env::var_os("CARGO_CFG_EXACT_NO_DATE_STYLES").is_none();
        let general = std::env::var_os("CARGO_CFG_EXACT_TEXT_ROOT").is_none();
        let code = Archive {
            paged: true,
            defaults,
            functions,
            live,
            rereads,
            timeouts,
            scalars,
            dates,
            shared_derives: true,
        };
        return Selection {
            send_keys: general,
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

/// Set `flag` when the product's links have `marker`. A build without links serves every plan.
#[allow(dead_code)]
pub fn marked(flag: &str, marker: &str) -> bool {
    println!("cargo:rerun-if-env-changed=EXACT_CORE_LINKS");
    println!("cargo:rustc-check-cfg=cfg({flag})");
    let enabled = std::env::var_os("EXACT_CORE_LINKS").is_none_or(|path| {
        let path = std::path::Path::new(&path);
        println!("cargo:rerun-if-changed={}", path.display());
        let links = std::fs::read_to_string(path).expect("read the generated core links");
        links.contains(marker)
    });
    if enabled {
        println!("cargo:rustc-cfg={flag}");
    }
    enabled
}

/// The cascade and the admission table must select the same properties.
#[allow(dead_code)]
pub fn style_readers() -> [bool; 4] {
    [
        marked("exact_inline_sides", code_links::INLINE_SIDES),
        marked("exact_grid_rows", code_links::GRID_ROWS),
        marked("exact_item_order", code_links::ITEM_ORDER),
        marked("exact_text_fit", code_links::TEXT_FIT),
    ]
}
