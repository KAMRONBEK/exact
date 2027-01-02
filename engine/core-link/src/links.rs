//! The links of a session that reads its plan at run time, for each column and target.
use super::*;

pub(crate) const DYNAMIC_STYLES: StyleUnit = StyleUnit {
    borders: Some(exact_core_plan::read_border),
    block: Some(exact_core_plan::unsupported_blocks::<true>),
    display_scope: Some(exact_core_plan::inputs_in_scope::<true>),
    grid: Some(grid::LINK),
    math: Some(style::math::attach),
    font_math: Some(style::math::resolve_font),
    typography: Some(exact_core_layout::with_text_fit),
    insets: Some(exact_core::layout_seam::enable_insets),
    named: Some(exact_core::style_ir::named::SCALED_WITH_LENGTHS),
    metric: Some(style::metric),
    baked: Some(exact_core_plan::baked::prepare_with::<STYLE_CHOICES>),
    paint: Some(&const { loader_paint::<BOUND_ROWS, true>() }),
    parse: style::parse,
    line_height: Some(exact_core_plan::LineHeights::with_theme(style::parse)),
    bind: Some(exact_core_plan::bind_painted_style),
    offsets: Some(&exact_core_plan::OFFSET_BASES),
};

/// Every link, each answering at run time: the dynamic loader's. Its style parser is given
/// no metric column and refuses a value one decides; [`dynamic`] is these links for a
/// session in a column.
pub const DYNAMIC: Links = Links {
    decoder: exact_core_plan::Decoder::with_timer_delays(
        u32::MAX,
        exact_plan::code_pool::PAGING_AVAILABLE,
        true,
    )
    .with_refusals()
    .with_live_reads()
    .with_timeouts()
    .with_field_defaults()
    .with_functions(),
    product: None,
    clipboard: Some(exact_core_plan::admit_clipboard::<true>),
    opcodes: exact_core_eval::supports,
    property_mask: exact_core_plan::PROPERTY_WORDS
        | exact_core_plan::LISTS
        | exact_core_plan::WINDOWS
        | exact_core_plan::SCROLL_ACTIONS
        | exact_core_plan::DELIVERED
        | exact_core_plan::UNREAD_ROWS
        | exact_core_plan::GUARD_CALLS
        | DISPLAY_CHOICES
        | exact_core_plan::NATIVE_BAR
        | exact_core_plan::TABS
        | exact_core_plan::PAINT_ORDER
        | exact_core_plan::VIEWPORT_MINIMA
        | HIDDEN_TEXT
        | exact_core_plan::TIMERS
        | exact_core_plan::IMAGES
        | exact_core_plan::DECODE_COMPONENTS
        | exact_core_plan::PAGINATED
        | COMPONENTS
        | exact_core_plan::ROOT_FONT
        | exact_core_plan::HOST_COMMANDS,
    style_column: None,
    uikit_row_inset: None,
    layout: Some(if cfg!(exact_inline_flex) {
        exact_core_layout::driver_inline_flex::<true, true>
    } else {
        exact_core_layout::driver_all_without_inline
    }),
    body: exact_core_plan::Bodies {
        admits: None,
        lower: exact_core_eval::lower,
    },
    run: Some(exact_core_eval::run),
    styles: Some(&DYNAMIC_STYLES),
    routes: Some(ROUTES),
    regions: Some(exact_core_plan::delivering(
        exact_core_plan::tab_regions_with::<REGION_ROWS>()
            .with_rows_beside()
            .with_paragraphs::<REGION_ROWS>()
            .with_descriptions(),
        |program, p, region, scope, kept| {
            exact_core_plan::delivered_tabs(program, p, region, scope, kept, |p, region| {
                Some(delivered(p).find(|fed| fed.0 == region)?.1)
            })
        },
    )),
    clips: Some(exact_core_plan::chosen_clips::<true>()),
    data: Some(&development::DATA),
    fetches: Some(exact_core_fetch::listing(
        exact_core_fetch::with_servers(exact_core_fetch::with_pages(
            exact_core_fetch::REFUSAL_FIELDS,
        )),
        |p, row, ty, body, held| {
            exact_core_fetch::listed(p, row, ty, body, held, |p, resource| {
                delivered(p).any(|fed| fed.1 == resource)
            })
        },
    )),
    theme: Some(development::dynamic_theme(exact_core_plan::ThemeLink {
        colour: style::theme_colour_value,
        ..THEME
    })),
    columns: Some(&exact_core_plan::ColumnLink {
        #[cfg(all(exact_core_dynamic, exact_inline_atoms))]
        atoms: crate::atoms::OPENED,
        #[cfg(any(
            all(
                any(not(exact_core_product), exact_core_dynamic),
                exact_field_decorations
            ),
            feature = "field-decorations"
        ))]
        decoration: crate::decorations::opened,
        ..exact_core_plan::TAB_COLUMNS
    }),
    native: Some(&NativeTables::DYNAMIC),
};

/// The columns of [`DYNAMIC`] for a host that hides any element by its `visibility`.
#[cfg(not(exact_core_product))]
pub const VISIBILITY_COLUMNS: &exact_core_plan::ColumnLink =
    &DYNAMIC.columns.unwrap().with_visibility();

/// Shared Apple hosts read a different plan on each launch.
pub const fn apple_columns(mac: bool) -> &'static exact_core_plan::ColumnLink {
    if mac {
        &const { STATUS_COLUMNS.with_apple_visibility() }
    } else {
        &const { DYNAMIC.columns.unwrap().with_apple_visibility() }
    }
}

/// The columns of [`DYNAMIC`] for a host that shows status items outside its windows.
pub const STATUS_COLUMNS: &exact_core_plan::ColumnLink =
    &DYNAMIC.columns.unwrap().with_status_items();

#[cfg(not(exact_core_product))]
const fn test_columns(authored: bool) -> exact_core_plan::ColumnLink {
    let mut columns = *DYNAMIC.columns.unwrap();
    columns.lenient = true;
    columns.authored = authored;
    columns.visibility = authored;
    columns
}

/// The links of an authored test with no host. The app can give a style a value that only
/// a host reads.
#[cfg(not(exact_core_product))]
pub fn lenient(mut links: Links) -> Links {
    links.columns = Some(&const { test_columns(false) });
    links
}

/// As [`lenient`], and the test carries `visibility` and ignores what only a host shows or
/// performs.
#[cfg(not(exact_core_product))]
pub fn authored(mut links: Links) -> Links {
    links.columns = Some(&const { test_columns(true) });
    links
}

// A dynamic session can evaluate the full condition. Product admission must
// also prove that the selected filter reader can evaluate it.
const fn product_styles<const ROWS: u32>(base: StyleUnit) -> StyleUnit {
    StyleUnit {
        paint: Some(&const { loader_paint::<ROWS, false>() }),
        display_scope: Some(exact_core_plan::style_in_scope::<true, true, 2>),
        ..base
    }
}

const PRODUCT_STYLES: StyleUnit = product_styles::<BOUND_ROWS>(DYNAMIC_STYLES);

/// Check the archive's filter choices with the editor's image and colour readers.
pub const fn ios_target() -> Links {
    const BASE: Links = dynamic_images(StyleColumn::Ios);
    const STYLES: StyleUnit = StyleUnit {
        paint: Some(&const { paired(loader_paint::<IMAGE_ROWS, false>()) }),
        ..product_styles::<IMAGE_ROWS>(*BASE.styles.unwrap())
    };
    Links {
        columns: Some(apple_columns(false)),
        native: Some(&NativeTables::UIKIT_WINDOW),
        styles: Some(&STYLES),
        ..BASE
    }
}

/// Dynamic links rejecting platform colour roles for literal-colour product admission
/// (`LLP 1252` D2.2).
pub(crate) const DYNAMIC_LITERAL_COLOURS: Links = Links {
    styles: Some(&StyleUnit {
        metric: Some(style::metric_literal_colours),
        parse: style::ios_literal,
        paint: Some(&const { paired(loader_paint::<BOUND_ROWS, false>()) }),
        ..PRODUCT_STYLES
    }),
    ..DYNAMIC
};

pub(crate) const APPKIT_LITERAL_COLOURS: Links = Links {
    styles: Some(&StyleUnit {
        metric: Some(style::appkit_metric),
        parse: appkit_literal,
        paint: Some(
            &const { loader_paint::<BOUND_ROWS, true>().with_accent_roles(style::appkit_pair) },
        ),
        ..DYNAMIC_STYLES
    }),
    ..DYNAMIC_LITERAL_COLOURS
};

/// Dynamic links find fetched lists at runtime. Product links name them at build time.
fn delivered(p: &Plan) -> impl Iterator<Item = (u32, u32)> {
    exact_core_plan::delivered_regions(p).into_iter()
}

pub(crate) const BOUND_ROWS: u32 =
    exact_core_plan::UNREAD_ROWS | exact_core_plan::GUARD_CALLS | exact_core_plan::ROOT_FONT;
pub(crate) const IMAGE_ROWS: u32 = BOUND_ROWS | exact_core_plan::IMAGES;
const REGION_ROWS: u32 = IMAGE_ROWS | COMPONENTS | HIDDEN_TEXT | exact_core_plan::TIMERS;

pub(crate) const fn loader_paint<const ROWS: u32, const PREVIEW: bool>() -> paint::PaintUnit {
    paint::loader_with::<ROWS, PREVIEW>()
        .rotation_checks::<{ exact_core_plan::presentation::ROTATION_GUARDS }, true>()
        .with_scale_origin()
}

/// The paint of a scene that carries pairs of colours: a role that follows `accent-color` is left
/// to the engine.
pub(crate) const fn paired(paint: paint::PaintUnit) -> paint::PaintUnit {
    paint.with_accent_roles(style::accent_pair)
}

/// The columns a session may be given.
pub(crate) const METRIC_COLUMNS: [StyleColumn; 6] = [
    StyleColumn::Web,
    StyleColumn::Ios,
    StyleColumn::Mac,
    StyleColumn::Neutral,
    StyleColumn::Material,
    StyleColumn::Terminal,
];

/// The style parser of a session in the column `METRIC_COLUMNS[COLUMN]`: what that column
/// decides is read there, and the rest as the parser with no column reads it.
pub(crate) fn parse_in<const COLUMN: usize>(
    plan: &Plan,
    binding: &exact_plan::BindingsRow,
    value: &Value,
) -> Option<Declaration> {
    style::parse_in_column(plan, binding, value, METRIC_COLUMNS[COLUMN])
}

/// The dynamic loader's links for a session in `column`: every value a metric column
/// decides is read in that one, at boot and at each later mount, and nothing reads the
/// process's switch (`exact_kernel_style::style::metrics::set_column`).
pub const fn dynamic(column: StyleColumn) -> Links {
    column_links::<BOUND_ROWS, false>(column)
}

/// Dynamic links for hosts whose scene catalogue admits image nodes even without
/// `--cfg exact_canvas_images` (such as Apple companion image archives).
pub const fn dynamic_images(column: StyleColumn) -> Links {
    column_links::<IMAGE_ROWS, false>(column)
}

/// Android can answer account calls in an Auth Tab without opening a partition.
pub fn android_accounts(mut links: Links, plan: &Plan) -> Links {
    if plan.account_call().is_some() {
        links.data = Some(if exact_core_plan::secret_header_names(plan).is_empty() {
            &const { development::DATA.with_public_account() }
        } else {
            &const { development::DATA.with_public_account().with_accounts() }
        });
    }
    links
}

pub(crate) const fn column_links<const ROWS: u32, const PRODUCT: bool>(
    column: StyleColumn,
) -> Links {
    const fn unit<const COLUMN: usize, const ROWS: u32, const PRODUCT: bool>() -> StyleUnit {
        if PRODUCT {
            return StyleUnit {
                parse: |p, b, v| style::product_literal(p, b, v, METRIC_COLUMNS[COLUMN], false),
                ..PRODUCT_STYLES
            };
        }
        StyleUnit {
            parse: parse_in::<COLUMN>,
            line_height: Some(exact_core_plan::LineHeights::with_theme(parse_in::<COLUMN>)),
            paint: Some(
                &const {
                    let paint = loader_paint::<ROWS, true>();
                    if exact_core_plan::supports_colour_roles(Some(METRIC_COLUMNS[COLUMN])) {
                        paint
                    } else {
                        paired(paint)
                    }
                },
            ),
            ..DYNAMIC_STYLES
        }
    }
    let styles: &'static StyleUnit = match column {
        StyleColumn::Web => &const { unit::<0, ROWS, PRODUCT>() },
        StyleColumn::Ios => &const { unit::<1, ROWS, PRODUCT>() },
        StyleColumn::Mac => &const { unit::<2, ROWS, PRODUCT>() },
        StyleColumn::Neutral => &const { unit::<3, ROWS, PRODUCT>() },
        StyleColumn::Material => &const { unit::<4, ROWS, PRODUCT>() },
        StyleColumn::Terminal => &const { unit::<5, ROWS, PRODUCT>() },
    };
    Links {
        style_column: Some(column),
        styles: Some(styles),
        ..DYNAMIC
    }
}

// The Mac host opens a session in the web column.
fn appkit_literal(plan: &Plan, b: &exact_plan::BindingsRow, value: &Value) -> Option<Declaration> {
    use exact_kernel_style::style::metrics::Column;
    let ink = || style::appkit_metric(plan, b, value, Column::Web);
    style::product_literal(plan, b, value, Column::Mac, true)
        .or_else(|| style::grouped_ink(b).then(ink).flatten())
}
