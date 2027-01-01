//! Engine selected by a product whose plan the incremental core admits whole (LLP 1190
//! C8): the core, with the links the tool generated for that plan, in place of the current
//! engine. The tool states the choice when it builds the product's archive.
#[cfg(exact_core_no_std)]
use alloc::{
    boxed::Box,
    string::{String, ToString},
};
use exact_core_engine::HostInputs;
use exact_core_plan::{Admitted, PlanInput, StyleColumn as Column};
use exact_engine_api::{Metrics, Platform, Viewport};
use exact_scene::text::{AxisOffer, Measurement, StyledPlatform};

#[cfg(all(not(exact_core_no_std), any(exact_host_appkit, test)))]
#[path = "mac_text.rs"]
mod mac_text;

/// The catalogue shares this record across literal plans. The text stays in the plan.
#[cfg(exact_text_root)]
const LINKS: exact_core_plan::Links = {
    use exact_core_plan::{Bodies, Decoder, Links, Product, TEXT_ROOT};
    // A literal is read directly from the plan. No evaluator body is admissible.
    Links {
        product: Some(&Product {
            flex: false,
            grid: false,
            buttons: false,
            bound_edges: &[],
        }),
        property_mask: TEXT_ROOT,
        decoder: Decoder::new(TEXT_ROOT, false),
        body: Bodies {
            admits: Some(|_| false),
            lower: |_| Err("a literal text root cannot run a body".into()),
        },
        opcodes: |_| true,
        layout: Some(exact_core_layout::driver_text_root),
        clipboard: None,
        style_column: None,
        uikit_row_inset: None,
        run: None,
        styles: None,
        routes: None,
        regions: None,
        clips: None,
        data: None,
        fetches: None,
        theme: None,
        columns: None,
        native: None,
    }
};
#[cfg(all(
    exact_core_product,
    not(any(exact_apple_world, exact_core_dynamic, exact_text_root))
))]
const LINKS: exact_core_plan::Links = include!(env!("EXACT_CORE_LINKS"));
#[cfg(all(exact_core_product, not(exact_apple_world), exact_core_dynamic))]
const LINKS: exact_core_plan::Links = {
    let mac = cfg!(exact_host_appkit);
    let links = exact_core_link::apple_window(mac, cfg!(exact_canvas_images))
        .with_clipboard_writer(cfg!(feature = "clipboard-writer"))
        .with_wakelock(cfg!(exact_wakelock));
    // The full text engine attaches its shaper to a driver of its own.
    #[cfg(feature = "tier2-text")]
    let links = exact_core_plan::Links {
        layout: Some(exact_core_layout::driver_all_tier2),
        ..links
    };
    links
};
#[cfg(any(not(exact_core_product), exact_apple_world))]
pub(super) const LINKS: exact_core_plan::Links = {
    #[cfg(all(
        exact_core_product,
        any(
            exact_field_decorations,
            exact_inline_atoms,
            exact_delivery_check,
            exact_check_update
        )
    ))]
    let app: exact_core_plan::Links = include!(env!("EXACT_CORE_LINKS"));
    #[cfg(all(exact_core_product, any(exact_field_decorations, exact_inline_atoms)))]
    let columns = app.columns;
    #[cfg(not(all(exact_core_product, any(exact_field_decorations, exact_inline_atoms))))]
    let columns = None;
    let links = drawing_links(cfg!(any(exact_orientationlock, test)), columns);
    #[cfg(all(exact_core_product, any(exact_delivery_check, exact_check_update)))]
    let links = drawing_delivery_links(links, app);
    // Hostless tests take the sound operations without a player.
    #[cfg(not(exact_core_product))]
    let links = {
        use exact_core_plan::native_tables::NativeTables;
        let mut links = links;
        links.native = Some(if cfg!(all(exact_sounds, exact_page)) {
            &NativeTables::UIKIT_SEQUENCE_OBSERVER
        } else {
            &NativeTables::UIKIT_OBSERVER
        });
        links
    };
    links
};

#[cfg(any(not(exact_core_product), exact_apple_world))]
const fn drawing_links(
    orientationlock: bool,
    columns: Option<&'static exact_core_plan::ColumnLink>,
) -> exact_core_plan::Links {
    // The engine has vertical text only when the app's generated links select it.
    let vertical = exact_core_engine::vertical_text_bit(1) != 0;
    let mut links = exact_core_link::drawing_window(COLUMN, vertical)
        .with_clipboard_writer(cfg!(feature = "clipboard-writer"))
        .with_wakelock(cfg!(any(exact_wakelock, test)))
        .with_orientationlock(orientationlock);
    // A drawing's generated columns also carry the app's named text styles.
    if columns.is_some() {
        links.columns = columns;
    }
    links
}

#[cfg(all(test, not(exact_core_product)))]
#[test]
fn drawing_keeps_the_apps_text_columns_and_orientation_reader() {
    use exact_core_plan::{COLUMNS, ORIENTATIONLOCK};
    let plain = drawing_links(false, None);
    let plan = contract::compile(
        r#"component App:
  state open = true
  view:
    text "Badge" visibility=(open ? "visible" : "hidden")
"#,
    )
    .unwrap();
    Admission::new(&plan, plain.in_column(Column::Ios)).unwrap();
    assert!(plain.columns.unwrap().projects_visibility());
    assert_eq!(plain.property_mask & ORIENTATIONLOCK, 0);
    let app = drawing_links(true, Some(&const { COLUMNS.with_visibility() }));
    assert!(app.columns.unwrap().visibility);
    assert_ne!(app.property_mask & ORIENTATIONLOCK, 0);
}

#[cfg(all(test, not(exact_core_product), target_os = "macos"))]
#[test]
fn drawing_update_keeps_the_session_selection_and_the_products_kinds() {
    let plan = contract::compile("component App:\n  view:\n    text \"Badge\"\n").unwrap();
    let drawing = drawing_links(false, None);
    let product = exact_core_plan::Links {
        decoder: drawing.decoder.with_kinds("node.View"),
        ..drawing
    };
    let links = drawing_delivery_links(drawing, product).in_column(COLUMN);
    Admission::new(&plan, drawing.in_column(COLUMN)).unwrap();
    let error = links
        .admit_update::<SESSION_DATA, SESSION_SELECTION>(
            exact_core_plan::AdmissionHost::AppKit,
            &plan,
        )
        .err()
        .unwrap();
    assert!(error.contains("node.Text"), "{error}");
    assert!(Admission::new(&plan, links)
        .err()
        .unwrap()
        .contains("node.Text"));
    assert_eq!((SESSION_DATA, SESSION_SELECTION), (true, u32::MAX));
}

#[cfg(any(
    test,
    all(exact_apple_world, any(exact_delivery_check, exact_check_update))
))]
const fn drawing_delivery_links(
    drawing: exact_core_plan::Links,
    product: exact_core_plan::Links,
) -> exact_core_plan::Links {
    exact_core_plan::Links {
        decoder: drawing.decoder.with_kinds_from(product.decoder),
        ..drawing
    }
}

const FULL_SESSION: bool = cfg!(any(not(exact_core_product), exact_apple_world));
const SESSION_DATA: bool = FULL_SESSION || LINKS.data.is_some();
const SESSION_SELECTION: u32 = if FULL_SESSION {
    u32::MAX
} else {
    LINKS.selection()
};

/// The session's engine: the core, with what this plan's links select and nothing else.
#[cfg(all(exact_core_product, not(exact_apple_world)))]
pub(super) type Interim = exact_core_engine::CoreEngine<
    SESSION_DATA,
    { exact_core_engine::edits(&LINKS) },
    { exact_core_engine::routes(&LINKS) },
    SESSION_SELECTION,
>;
#[cfg(any(not(exact_core_product), exact_apple_world))]
pub(super) type Interim = exact_core_engine::CoreEngine;

/// Keep per-app and stamped products on the same style metrics.
pub(super) const COLUMN: Column = if cfg!(any(
    target_os = "ios",
    all(
        not(exact_core_product),
        any(exact_button_metrics, exact_key_routes)
    )
)) {
    // The portable worker harness requests the same UIKit admission as a device.
    Column::Ios
} else {
    Column::Web
};

type Admission = Admitted<SESSION_DATA, SESSION_SELECTION>;

type AdmissionResult = Result<Admission, String>;

#[cfg(all(exact_core_product, not(exact_core_no_std)))]
pub(super) struct WindowProduct {
    pub(super) app: std::sync::Arc<exact_core_engine::ExactApp>,
    admission: std::sync::Mutex<Option<(Option<exact_core_plan::UIKitRowInsets>, AdmissionResult)>>,
}

#[cfg(all(exact_core_product, not(exact_core_no_std)))]
impl WindowProduct {
    pub(super) fn new(input: PlanInput) -> Self {
        let app = exact_core_engine::ExactApp::new(input);
        #[cfg(all(target_vendor = "apple", exact_kept_mutations))]
        crate::kept_folder::install(&app);
        Self {
            app,
            admission: Default::default(),
        }
    }

    // AppKit workers can open sibling windows concurrently. The archive fixes
    // the product, presenter and style column. Only UIKit's inset can vary.
    fn admitted(
        &self,
        inset: Option<exact_core_plan::UIKitRowInsets>,
        inspect: impl FnOnce() -> AdmissionResult,
    ) -> AdmissionResult {
        let mut cached = self
            .admission
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match &*cached {
            Some((first, result)) if *first == inset => result.clone(),
            Some(_) => {
                drop(cached);
                inspect()
            }
            None => {
                let result = inspect();
                *cached = Some((inset, result.clone()));
                result
            }
        }
    }

    pub(super) fn window(
        &self,
        id: u64,
        measure: impl Measurer,
        viewport: Viewport,
    ) -> Result<Interim, String> {
        product(
            self.app.plan_input(),
            id,
            measure,
            viewport,
            |input, links| self.admitted(links.uikit_row_inset, || Admission::new(input, links)),
        )
    }
}

#[cfg(all(test, exact_core_product, not(exact_core_no_std)))]
#[path = "window_admission_tests.rs"]
mod window_admission_tests;

fn product(
    plan: PlanInput,
    id: u64,
    measure: impl Measurer,
    viewport: Viewport,
    admit: impl FnOnce(PlanInput, exact_core_plan::Links) -> AdmissionResult,
) -> Result<Interim, String> {
    let links = LINKS.in_column(COLUMN);
    let host = HostInputs {
        viewport,
        platform: measure.for_plan(plan.plan()),
        column: COLUMN,
    };
    #[cfg(all(exact_grouped_rows, target_os = "ios"))]
    let (links, card_floor) = {
        let mut links = links;
        let mut card_floor = None;
        if cfg!(all(exact_core_product, not(exact_core_dynamic)))
            || exact_core_plan::presentation::has_grouped_rows(plan.plan())
        {
            unsafe extern "C" {
                fn exact_uikit_grouped_insets(
                    row: *mut f32,
                    margin: *mut f32,
                    floor: *mut f32,
                ) -> bool;
            }
            // The host resolves the immutable metrics before starting a layout worker.
            let (mut inset, mut margin, mut floor) = (0., 0., 0.);
            if unsafe { exact_uikit_grouped_insets(&mut inset, &mut margin, &mut floor) } {
                card_floor = Some(floor);
            }
            let units = |value| {
                exact_core::layout_seam::point_units(value)
                    .ok()
                    .and_then(|n| u16::try_from(n).ok())
                    .ok_or("invalid UIKit grouped row inset")
            };
            links.uikit_row_inset = Some(exact_core_plan::UIKitRowInsets {
                inner: units(inset)?,
                outer: units(margin)?,
            });
        }
        (links, card_floor)
    };
    #[cfg(exact_switch_control)]
    let switches = cfg!(all(exact_core_product, not(exact_core_dynamic)))
        || exact_core_plan::needs_switch(plan.plan());
    #[cfg(all(target_vendor = "apple", any(exact_root_settings, exact_core_dynamic)))]
    let settings = !cfg!(exact_core_dynamic) || plan.plan().root_settings_required();
    #[cfg(all(exact_core_product, not(exact_apple_world), exact_core_dynamic))]
    let row_pairs = crate::plan_has_list(plan.plan());
    #[cfg(all(exact_core_product, not(exact_apple_world), not(exact_core_dynamic)))]
    let row_pairs = const { LINKS.selection() & exact_core_plan::WINDOWS != 0 };
    #[cfg(all(feature = "tier2-text", exact_tier2_text))]
    let shared = plan.plan().clone();
    #[cfg(all(
        target_vendor = "apple",
        not(exact_core_no_std),
        any(test, exact_core_dynamic, exact_bundle_version)
    ))]
    let reads_version = exact_core_plan::host_facts::reads_bundle_version(plan.plan());
    #[cfg(all(exact_share_files, target_vendor = "apple", not(exact_core_no_std)))]
    let files = can_share_files(
        plan.plan(),
        core_foundation::bundle::CFBundle::main_bundle()
            .bundle_resources_url()
            .and_then(|url| url.to_path())
            .is_some_and(|dir| dir.join("ExactShareReads.json").is_file()),
    );
    let mut engine = Interim::product_with(plan, id, host, links, admit)?;
    #[cfg(all(exact_share_files, target_vendor = "apple", not(exact_core_no_std)))]
    if files {
        engine.update_host_facts(|facts| {
            facts
                .window_page
                .get_or_insert_with(Default::default)
                .can_share_files = true;
        });
    }
    #[cfg(all(
        target_vendor = "apple",
        not(exact_core_no_std),
        any(test, exact_core_dynamic, exact_bundle_version)
    ))]
    if reads_version {
        engine.set_delivery(bundle_delivery());
    }
    prepare_apple(&mut engine);
    #[cfg(all(exact_grouped_rows, target_os = "ios"))]
    if let Some(points) = card_floor {
        engine.set_grouped_card_floor(points)?;
    }
    #[cfg(exact_switch_control)]
    if switches {
        unsafe extern "C" {
            fn exact_uikit_switch_metrics(out: &mut Metrics);
        }
        let mut frame = Metrics::default();
        // Switch products construct sessions on the main actor. Only the size enters layout.
        unsafe { exact_uikit_switch_metrics(&mut frame) };
        engine.set_switch_size(frame.width, frame.height)?;
    }
    #[cfg(all(target_vendor = "apple", any(exact_root_settings, exact_core_dynamic)))]
    if settings {
        crate::settings::install(&mut engine);
    }
    #[cfg(all(exact_core_product, not(exact_apple_world)))]
    if row_pairs {
        engine.set_row_pairs(Some(crate::default_row_pairs()));
    }
    #[cfg(all(feature = "tier2-text", exact_tier2_text))]
    crate::tier2_text::install(&mut engine, &shared);
    Ok(engine)
}

/// The platform's plain measurer answering the core's styled request as the current
/// engine's plain constructors have it answered: the runs' text at the first run's size.
struct Plain(Box<dyn Platform>);
impl StyledPlatform for Plain {
    fn measure(&self, request: &Measurement<'_>) -> Metrics {
        let width = match request.width {
            AxisOffer::Definite(width) => width,
            AxisOffer::MinContent => 0.,
            AxisOffer::MaxContent => f32::INFINITY,
        };
        let size = request.runs[0].style.font_size;
        if let [run] = request.runs {
            return self.0.measure(&run.text, size, width);
        }
        let text: String = request
            .runs
            .iter()
            .map(|run| AsRef::<str>::as_ref(&run.text))
            .collect();
        self.0.measure(&text, size, width)
    }
}

pub(super) fn decode<const TABLES: u128>(
    bytes: &[u8],
    check_seek: bool,
) -> Result<exact_core_plan::PlanInput, String> {
    use exact_core_plan::PlanInput;
    let input = match crate::bundled_plan(bytes) {
        Some(bundle) => PlanInput::decode_mapped::<TABLES>(bundle),
        None => PlanInput::decode_product::<TABLES, { LINKS.paged_code() }>(bytes),
    }
    .map_err(|e| e.to_string())?;
    #[cfg(not(exact_core_no_std))]
    if check_seek && exact_core_plan::list_seek_required(input.plan()) {
        return Err("missing links: seek; supply these capability links".into());
    }
    #[cfg(exact_core_no_std)]
    let _ = check_seek;
    Ok(input)
}

#[cfg(all(test, not(exact_core_product)))]
#[test]
fn shared_delivery_admits_every_kind_in_the_account_build() {
    let entry = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../contract/tests/fixtures/account/app.contract");
    let contract::PortCompiled::Collection(app) =
        contract::compile_path_ported_for_target(&entry, "ios").unwrap()
    else {
        panic!("expected an account collection")
    };
    let plan = required_links::account_update(&app.envelope).unwrap();
    assert!(required_links::account_update(&plan.encode()).is_err());
    let links = required_links::account_links(&plan);
    assert_eq!(links.style_column, Some(Column::Web));
    let admitted = links
        .admit_update::<SESSION_DATA, SESSION_SELECTION>(
            exact_core_plan::AdmissionHost::UIKit,
            &plan,
        )
        .unwrap();
    assert_eq!(
        exact_core_plan::kinds(&plan, &admitted.used),
        exact_core_link::kinds(app.plan.plan()).unwrap()
    );
    let registry = required_links::scan_required_links(&app.plan, true);
    assert!(
        required_links::registry_kinds(&plan).eq(required_links::required_rows(&registry)
            .into_iter()
            .map(|row| format!("registry.{row}")))
    );

    use exact_plan::code_links::Archive;
    let record = exact_apple_tool::build::delivery::LinkedValues::account(&plan, false).unwrap();
    assert!(record.readers.iter().any(|name| name == "archive.numerals"));
    for kind in record.readers {
        let flag = kind.strip_prefix("archive.").unwrap();
        let code = Archive::parse(&format!("flat+{flag}")).unwrap();
        assert_eq!(
            required_links::account_readers(code).collect::<Vec<_>>(),
            [kind]
        );
    }
    let fixed = Archive::parse("paged+rereads+answers+shared+code-shapes").unwrap();
    assert_eq!(required_links::account_readers(fixed).next(), None);
}

#[cfg(all(test, not(exact_core_product)))]
#[test]
fn shared_delivery_requires_the_installed_seek_row() {
    let plan = contract::compile(
        r#"component App:
  action go:
    scrollIntoView("feed", 80)
  view:
    column:
      button "Go" press=go
      list id="feed" virtualized=true width=180 height=80 estimated-item-height=20:
        for i in range(81) key=i:
          text `${i}` height=20
"#,
    )
    .unwrap();
    let bytes = plan.encode();
    let check = |installed: &str| {
        let mut reason = [0; 256];
        let len = unsafe {
            exact_apple_check_update(
                bytes.as_ptr(),
                bytes.len(),
                installed.as_ptr(),
                installed.len(),
                reason.as_mut_ptr(),
                reason.len(),
            )
        };
        String::from_utf8(reason[..len].to_vec()).unwrap()
    };
    let kinds = exact_core_link::kinds(&plan).unwrap().join(" ");
    let installed = format!("{kinds} registry.lists");
    let refusal = check(&installed);
    assert!(refusal.contains("registry.list_seek"), "{refusal:?}");
    assert_eq!(check(&format!("{installed} registry.list_seek")), "");
}

#[cfg(all(any(test, exact_delivery_check), not(exact_core_product)))]
#[path = "required_links.rs"]
mod required_links;

/// Admit the staged plan with the installed engine's links before selection or launch.
///
/// # Safety
/// The two inputs are readable for their given lengths and the output can hold `capacity` bytes.
#[cfg(any(test, exact_delivery_check, exact_check_update))]
#[no_mangle]
pub unsafe extern "C" fn exact_apple_check_update(
    bytes: *const u8,
    len: usize,
    kinds: *const u8,
    count: usize,
    output: *mut u8,
    capacity: usize,
) -> usize {
    let inspect = || -> Result<(), String> {
        if len == 0 {
            return Err("empty update plan".into());
        }
        let bytes = core::slice::from_raw_parts(bytes, len);
        #[cfg(all(exact_delivery_check, exact_update_collection))]
        let input = required_links::account_update(bytes)?;
        #[cfg(all(exact_delivery_check, exact_update_collection))]
        let (plan, links) = (&input, required_links::account_links(&input));
        #[cfg(not(all(exact_delivery_check, exact_update_collection)))]
        let input = decode::<INSPECTION_TABLES>(bytes, false)?;
        #[cfg(not(all(exact_delivery_check, exact_update_collection)))]
        let (plan, links) = (input.plan(), LINKS.in_column(COLUMN));
        let host = if cfg!(exact_check_update) {
            exact_core_plan::AdmissionHost::AppKit
        } else {
            exact_core_plan::AdmissionHost::UIKit
        };
        // Shared archives rely on the Swift host to select views and registry rows.
        if cfg!(all(exact_delivery_check, not(exact_core_product))) && count == 0 {
            return Err("Missing the installed view’s kinds. Rebuild the app.".into());
        }
        let own = if count == 0 {
            &[]
        } else {
            core::slice::from_raw_parts(kinds, count)
        };
        let require = |kind: &str| -> Result<(), String> {
            if own
                .split(|&b| b == b' ')
                .any(|name| name == kind.as_bytes())
            {
                Ok(())
            } else {
                Err(alloc::format!(
                    "missing {kind}. Rebuild the app with this feature."
                ))
            }
        };
        // A compact admission table can omit the name of an unlinked style.
        #[cfg(all(exact_delivery_check, exact_update_collection))]
        for kind in required_links::account_readers(exact_core_link::archive_code(plan)) {
            require(kind)?;
        }
        let admitted = links.admit_update::<SESSION_DATA, SESSION_SELECTION>(host, plan)?;
        if !cfg!(exact_check_update) && count != 0 {
            let needed = exact_core_plan::kinds(plan, &admitted.used);
            #[cfg(all(any(test, exact_delivery_check), not(exact_core_product)))]
            let needed = needed
                .into_iter()
                .chain(required_links::registry_kinds(plan));
            for kind in needed {
                require(&kind)?;
            }
        }
        Ok(())
    };
    let Err(reason) = inspect() else { return 0 };
    let len = reason.len().min(capacity);
    core::ptr::copy_nonoverlapping(reason.as_ptr(), output, len);
    len
}

/// # Safety
/// Both the staged plan and the installed NUL-separated names must be readable.
#[cfg(any(test, exact_mac_save))]
#[no_mangle]
pub unsafe extern "C" fn exact_mac_save_matches(
    bytes: *const u8,
    len: usize,
    binding: *const u8,
    count: usize,
) -> bool {
    let bytes = core::slice::from_raw_parts(bytes, len);
    crate::let_or_return!(Ok(input) = decode::<INSPECTION_TABLES>(bytes, false) => false);
    let names = core::slice::from_raw_parts(binding, count);
    crate::let_or_return!(Ok(names) = core::str::from_utf8(names) => false);
    let mut names = names.split('\0');
    crate::let_or_return!(Some(button) = names.next() => false);
    crate::let_or_return!(Some(indicator) = names.next() => false);
    exact_core_plan::workspace_save(input.plan(), button, indicator)
        .is_some_and(|write| write.into_iter().eq(names))
}

/// Check the reader installed with this binary before accepting a staged plan.
/// The workspace test ID and column IDs cannot contain NUL.
///
/// # Safety
/// Both buffers must remain readable for the duration of the call.
#[cfg(any(test, exact_mac_table))]
#[no_mangle]
pub unsafe extern "C" fn exact_mac_table_matches(
    bytes: *const u8,
    len: usize,
    identifiers: *const u8,
    count: usize,
    activation: bool,
    type_select: bool,
) -> bool {
    use exact_core_plan::{native_tables::workspace_table, node_bindings, BindingKey};
    let bytes = core::slice::from_raw_parts(bytes, len);
    crate::let_or_return!(Ok(input) = decode::<INSPECTION_TABLES>(bytes, false) => false);
    let plan = input.plan();
    let mut ids = core::slice::from_raw_parts(identifiers, count).split(|&b| b == 0);
    let name = ids.next().unwrap();
    let mut tables = plan.nodes.iter().enumerate().filter(|(_, node)| {
        node_bindings(plan, node)
            .find(|b| b.is_prop(exact_schema::PropId::TestId))
            .and_then(|b| b.direct_text(plan))
            .is_some_and(|s| s.as_bytes() == name)
    });
    crate::let_or_return!(Some((i, _)) = tables.next() => false);
    tables.next().is_none()
        && workspace_table(plan, exact_plan::NodesId(i as u32)).is_ok_and(|table| {
            table.unsupported_double_click(plan, activation).is_none()
                && table.unsupported_type_select(plan, type_select).is_none()
                && table.columns.iter().map(|s| s.as_bytes()).eq(ids)
        })
}

pub(super) const INSPECTION_TABLES: u128 = LINKS.inspection_tables::<{ LINKS.selection() }>();

// Styled sessions inspect run tables even in a fixed product. Only styled
// AppKit list windows cache CoreText answers for the loaded plan.
pub(super) trait Measurer {
    fn load(bytes: &[u8], check_seek: bool) -> Result<exact_core_plan::PlanInput, String> {
        decode::<INSPECTION_TABLES>(bytes, check_seek)
    }
    fn for_plan(self, plan: &exact_plan::Plan) -> Box<dyn StyledPlatform>;
}

impl Measurer for Box<dyn Platform> {
    #[cfg(not(exact_core_dynamic))]
    fn load(bytes: &[u8], check_seek: bool) -> Result<exact_core_plan::PlanInput, String> {
        decode::<{ LINKS.admitted_tables_mask() }>(bytes, check_seek)
    }

    fn for_plan(self, _: &exact_plan::Plan) -> Box<dyn StyledPlatform> {
        Box::new(Plain(self))
    }
}

#[cfg(not(exact_core_no_std))]
impl Measurer for Box<dyn StyledPlatform> {
    fn for_plan(self, _plan: &exact_plan::Plan) -> Box<dyn StyledPlatform> {
        #[cfg(exact_host_appkit)]
        return mac_text::for_plan(self, _plan);
        #[cfg(not(exact_host_appkit))]
        self
    }
}

pub(super) fn engine<M: Measurer>(
    bytes: &[u8],
    id: u64,
    measure: M,
    viewport: Viewport,
    check_seek: bool,
) -> Result<Interim, String> {
    product(
        M::load(bytes, check_seek)?,
        id,
        measure,
        viewport,
        Admission::new,
    )
}

pub const ROUTES_LINKED: bool = exact_core_engine::routes(&LINKS);

/// Fixed products share the session's plan validator with preload.
pub const LAUNCH_TABLES: u128 = launch_tables(&LINKS);

const fn launch_tables(links: &exact_core_plan::Links) -> u128 {
    if links.product.is_some() {
        links.admitted_tables_mask()
    } else {
        exact_plan::table_id::ALL_MASK
    }
}

#[cfg(all(test, not(exact_core_product)))]
#[test]
fn writing_mode_opens_in_the_development_archive() {
    let plan = contract::compile(
        r#"component App:
  view:
    text "今日" height=130 writing-mode="vertical-rl"
"#,
    )
    .unwrap();
    Admission::new(&plan, LINKS.in_column(Column::Ios)).unwrap();
}

#[cfg(all(test, not(exact_core_product)))]
#[test]
fn launch_tables_follow_the_product() {
    use exact_core_plan::{Decoder, Links, Product, TEXT_ROOT};
    use exact_plan::table_id::ALL_MASK;

    let fixed = Links {
        product: Some(&Product {
            flex: false,
            grid: false,
            buttons: false,
            bound_edges: &[],
        }),
        property_mask: TEXT_ROOT,
        decoder: Decoder::new(TEXT_ROOT, false),
        ..LINKS
    };
    assert_ne!(fixed.admitted_tables_mask(), ALL_MASK);
    assert_eq!(launch_tables(&fixed), fixed.admitted_tables_mask());
    assert_eq!(LAUNCH_TABLES, ALL_MASK);
}

#[cfg(exact_host_appkit)]
pub const PAGE_LINKED: bool = match LINKS.data {
    Some(data) => data.reads_page(),
    None => false,
};

#[cfg(any(exact_wall_clock, all(test, unix)))]
#[path = "utc_offset.rs"]
mod local;

#[cfg(any(test, all(exact_preview_clock, exact_wall_clock)))]
fn preview_seconds(epoch: f64) -> i64 {
    (epoch / 1000.).floor() as i64
}

#[test]
fn preview_offset_uses_the_second_containing_the_instant() {
    assert_eq!(preview_seconds(-86_400_000.), -86_400);
    assert_eq!(preview_seconds(-0.5), -1);
    #[cfg(unix)]
    assert!(local::utc_offset(preview_seconds(-0.5))
        .unwrap()
        .is_finite());
    assert_eq!(preview_seconds(999.5), 0);
}

#[cfg(any(test, all(exact_preview_clock, exact_wall_clock)))]
fn parse_preview_clock(value: &str) -> Result<Option<f64>, &'static str> {
    value
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| exact_core_plan::live_time::instant(*v))
        .map(Some)
        .ok_or("invalid preview.now")
}

#[test]
fn preview_clock_reads_contract_dates() {
    assert_eq!(parse_preview_clock("-1\n"), Ok(Some(-1.)));
    assert_eq!(parse_preview_clock("1e30"), Err("invalid preview.now"));
}

#[cfg(all(exact_preview_clock, exact_wall_clock))]
fn preview_clock() -> Result<Option<f64>, &'static str> {
    let executable = std::env::current_exe().map_err(|_| "cannot locate preview executable")?;
    let root = executable.parent().ok_or("cannot locate preview bundle")?;
    #[cfg(target_os = "macos")]
    let root = root.join("../Resources");
    match std::fs::read_to_string(root.join("preview.now")) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err("cannot read preview.now"),
        Ok(value) => parse_preview_clock(&value),
    }
}

#[cfg(any(exact_wall_clock, all(test, unix)))]
pub fn wall_clock(
    facts: &mut exact_core_plan::host_facts::HostFacts,
) -> Result<(f64, f64), &'static str> {
    let mut now = core::mem::MaybeUninit::<libc::timespec>::uninit();
    // SAFETY: clock_gettime initializes the local record on success.
    let now = unsafe {
        if libc::clock_gettime(libc::CLOCK_REALTIME, now.as_mut_ptr()) != 0 {
            return Err("the system date is unavailable");
        }
        now.assume_init()
    };
    if now.tv_sec < 0 {
        return Err("the system date precedes the Unix epoch");
    }
    let seconds = i64::from(now.tv_sec);
    let epoch = seconds as f64 * 1_000. + now.tv_nsec as f64 / 1_000_000.;
    #[cfg(all(exact_preview_clock, exact_wall_clock))]
    let (epoch, seconds) = {
        facts.preview_now = preview_clock()?;
        match facts.preview_now {
            Some(date) => (date, preview_seconds(date)),
            None => (epoch, seconds),
        }
    };
    let offset = local::utc_offset(seconds)?;
    #[cfg(target_vendor = "apple")]
    {
        let (zone, locale) = clock_place::device();
        clock_place::apply(facts, (&zone, &locale, clock_place::first_weekday()));
        if facts.seed == 0. {
            // SAFETY: arc4random has no preconditions.
            facts.seed = unsafe { libc::arc4random() }.into();
        }
    }
    #[cfg(not(target_vendor = "apple"))]
    let _ = facts;
    Ok((epoch, offset))
}

#[cfg(any(
    all(exact_wall_clock, target_vendor = "apple"),
    all(target_vendor = "apple", not(exact_core_product)),
    all(test, unix)
))]
#[path = "clock_place.rs"]
pub(super) mod clock_place;

#[cfg(all(
    target_vendor = "apple",
    not(exact_core_no_std),
    any(test, exact_core_dynamic, exact_bundle_version)
))]
pub fn bundle_delivery() -> exact_core_plan::host_facts::DeliveryFacts {
    let mut delivery = Default::default();
    let info = core_foundation::bundle::CFBundle::main_bundle().info_dictionary();
    set_bundle_version(&mut delivery, &info);
    delivery
}

#[cfg(all(
    target_vendor = "apple",
    not(exact_core_no_std),
    any(test, exact_core_dynamic, exact_bundle_version)
))]
fn set_bundle_version(
    delivery: &mut exact_core_plan::host_facts::DeliveryFacts,
    info: &core_foundation::dictionary::CFDictionary<
        core_foundation::string::CFString,
        core_foundation::base::CFType,
    >,
) {
    use core_foundation::string::CFString;
    let read = |key: &str| {
        info.find(CFString::new(key))
            .and_then(|value| value.downcast::<CFString>())
            .map(|text| text.to_string())
            .unwrap_or_default()
    };
    delivery.version = read("CFBundleShortVersionString");
    delivery.build_number = read("CFBundleVersion");
}

#[cfg(exact_native_measure)]
pub fn measure_native(tag: &str, props: &str, width: f32) -> Option<(f32, Option<f32>)> {
    unsafe extern "C" {
        fn exact_measure_native(
            tag: *const u8,
            tag_len: usize,
            props: *const u8,
            props_len: usize,
            width: f32,
            baseline: &mut f32,
        ) -> f32;
    }
    let mut baseline = -1.;
    // Only a direct Apple session links this factory. Both slices live through the call.
    let height = unsafe {
        exact_measure_native(
            tag.as_ptr(),
            tag.len(),
            props.as_ptr(),
            props.len(),
            width,
            &mut baseline,
        )
    };
    (height > 0.).then_some((height, (baseline >= 0.).then_some(baseline)))
}

/// Both the session and collection hosts install control metrics before the first layout.
pub fn prepare_buttons(engine: &mut Interim) {
    engine.set_native_button_sizing(true);
    #[cfg(all(target_os = "ios", exact_button_subtitles))]
    {
        unsafe extern "C" {
            fn exact_uikit_scales_small_subtitles() -> bool;
        }
        // Only the runtime's choice of text style crosses to the layout worker.
        engine.set_small_subtitle_scaling(unsafe { exact_uikit_scales_small_subtitles() });
    }
}

#[cfg(all(
    any(exact_share_files, test),
    target_vendor = "apple",
    not(exact_core_no_std)
))]
fn can_share_files(_plan: &exact_plan::Plan, installed: bool) -> bool {
    // Quick Look needs the same read table, even when no action shares a file.
    #[cfg(any(test, exact_core_dynamic))]
    let installed = installed
        && exact_core_plan::share_required(_plan)
        && exact_plan_analysis::arguments::plan_shares_files(
            _plan,
            if cfg!(exact_host_appkit) {
                "macos"
            } else {
                "ios"
            },
            true,
        );
    installed
}

fn prepare_apple(engine: &mut Interim) {
    #[cfg(any(exact_wall_clock, all(test, unix)))]
    engine.set_wall_clock(wall_clock);
    prepare_buttons(engine);
    #[cfg(exact_native_measure)]
    engine.set_native_view_measure(measure_native);
    #[cfg(all(target_os = "ios", not(exact_no_system_spacing)))]
    engine.set_display_scale(crate::display::scale());
    // A newly constructed window is not key yet. Seed before the first open, including
    // secondary windows that run their launch actions inside the constructor.
    #[cfg(exact_host_appkit)]
    if PAGE_LINKED {
        engine.set_window_focus(false);
    }
}

/// # Safety
/// The caller exclusively owns this live standalone session for the turn.
#[cfg(any(exact_wall_clock, all(test, unix)))]
#[no_mangle]
pub unsafe extern "C" fn exact_session_refresh_wall_clock(raw: *mut core::ffi::c_void) -> bool {
    let session = &mut *raw.cast::<crate::Session>();
    let settle = session.settler();
    let result = session.engine().and_then(|loaded| {
        loaded.engine.refresh_wall_clock()?;
        settle(loaded);
        Ok(())
    });
    session.record(result)
}

#[cfg(all(test, target_vendor = "apple", not(exact_core_no_std)))]
#[path = "bundle_version_tests.rs"]
mod bundle_version_tests;

#[cfg(all(any(exact_app_intents, test), not(exact_apple_canvas)))]
#[path = "tool_arguments.rs"]
mod tool_arguments;

#[cfg(all(any(exact_app_intents, test), not(exact_apple_canvas)))]
#[derive(Debug, PartialEq)]
#[repr(u8)]
pub enum ToolStatus {
    Invalid = 0,
    Accepted = 1,
    MissingEntity = 2,
}

/// # Safety
/// The session owner lends the session exclusively, a readable argument buffer and writable result and failure outputs.
#[cfg(all(any(exact_app_intents, test), not(exact_apple_canvas)))]
#[no_mangle]
pub unsafe extern "C" fn exact_session_tool(
    raw: *mut crate::Session,
    action: u32,
    result: u32,
    fails: u32,
    bytes: *const u8,
    len: usize,
    answer: *mut f64,
    failed: *mut bool,
) -> ToolStatus {
    let mut missing = false;
    let session = &mut *raw;
    let mut call = || {
        if bytes.is_null() || len == 0 {
            return Err(String::from("App Intent arguments are missing"));
        }
        let input = core::slice::from_raw_parts(bytes, len);
        let settle = session.settler();
        let loaded = session.engine()?;
        let value = loaded.engine.local_tool(
            action,
            (result != u32::MAX).then_some(result),
            (fails != u32::MAX).then_some(fails),
            |engine| tool_arguments::read(engine, input, &mut missing),
        );
        settle(loaded);
        (*answer, *failed) =
            value.ok_or_else(|| String::from("App Intent could not read the tool outcome"))?;
        Ok(())
    };
    let result = call();
    if session.record(result) {
        ToolStatus::Accepted
    } else if missing {
        ToolStatus::MissingEntity
    } else {
        ToolStatus::Invalid
    }
}
