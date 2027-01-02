//! Per-compilation context for `contract-lower` (`LLP 1243.003` D1, `P12`).
//!
//! Replaces the crate's former thread-local compiler state (`icons`, `native_typed`, `scale`,
//! `control_roles`, `var_tokens`, `theme`, `theme/packages`, `theme/retained`, `theme/rows`) with
//! explicit per-lowering state owned by [`crate::Lowerer`] and threaded into helper checks.

use crate::icons::{Resolved as ResolvedIcon, Target as IconTarget};
use crate::native_typed::DeclaredView;
use crate::params::ParamToken;
use crate::theme::retained::DesignScan;
use crate::theme::rows::{Left, Row};
use crate::var_tokens::Noted as NotedDesign;
use contract_syntax::Span;
use exact_forma as forma;
use exact_kernel_style::style::relative::{Unit, MEDIUM};
use exact_kernel_style::style::{Env, GridLine, GridPlacement};
use exact_kernel_style::{RowValue, StyleId, StyleProps, StyleValue, StyleValueError};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

/// Early-stop mode for the design server's retention and write-check builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopMode {
    /// Stop once the design's retention and synthetic candidates are known.
    RetentionOnly,
    /// Stop before the view's first element, and after the first refusal.
    BeforeView,
    /// Stop after the first refusal anywhere in lowering.
    FirstRefusal,
}

/// The platform whose shortcut labels a plan without a host gives. No browser reports a keyboard, so
/// `Mod` is Control as on one that is not Apple's.
pub const HOSTLESS_KEYBOARD: &str = "linux";

/// Optional controls passed into a lowering run (`LLP 1243.003` D1).
#[derive(Clone, Default)]
pub struct LowerOptions {
    /// The explicit publication target, absent for portable plans.
    pub shortcut_platform: Option<&'static str>,
    /// The host that a check or a build names. Also set for the compile of the whole program,
    /// which has no publication target.
    pub named_host: Option<&'static str>,
    /// The program keeps the arms that the named host never shows. The program without them is
    /// compiled for that host as well, and only that compile refuses what the host lacks.
    pub every_arm: bool,
    /// The plan runs without a host, so nothing in it may depend on the machine that compiles it.
    pub hostless: bool,
    /// True only for an explicit Android publication or check.
    pub android_target: bool,
    /// True only for an explicit iOS publication or check.
    pub ios_target: bool,
    /// Admit web-only handlers during a web build or language check.
    pub web_target: bool,
    /// The page finds the element of each ID reference in the browser (`web_mounted_references`),
    /// so a `dialog` can hold a shared body that has an `id`. Takes effect with `web_target`.
    pub web_mounted_references: bool,
    /// Give each view of a route room to grow ([`crate::spacing`]), for a page that keeps the
    /// views it has loaded.
    pub spaced_views: bool,
    /// The routes to check a named path against, if a path can open another one of them.
    pub reserved_routes: Option<exact_route::Table>,
    /// Declared package views for this compilation, keyed by tag.
    pub declared_views: BTreeMap<String, DeclaredView>,
    /// Optional early-stop mode for design-server builds.
    pub stop: Option<StopMode>,
    /// Whether to compute and capture the reusable design scan, literal rows, and retention.
    pub keep_design_scan: bool,
    /// Previously validated design scan offered for reuse.
    pub offered_design_scan: Option<DesignScan>,
    /// Collect SVG lookups for a live preview, including unsuccessful reads.
    pub observe_icon_paths: bool,
    /// Capture the per-component framing admission census (`LLP 1191` S4a, `LLP 1243.002` D4).
    pub capture_framing_census: bool,
    /// Write the decisions before lowering each candidate plan.
    pub costs: Option<std::sync::Arc<crate::CostOutput>>,
    /// Record target selection and asset reads ([`LowerCapture::reads`]).
    pub record_reads: bool,
    /// Components to expand inside a `canvas` or a `button`, which takes the platform's look from
    /// a button in them. Lowering adds to it when it compiles a page again.
    pub in_box: std::collections::BTreeSet<String>,
}

/// Lowering outputs requested by design tools and live previews.
#[derive(Clone, Default)]
pub struct LowerCapture {
    /// Authored SVG paths, before following links.
    pub icon_paths: Vec<PathBuf>,
    /// The last design's view retention and native-param roots (D7).
    pub retention: Option<forma::Retention>,
    /// Synthetic token expressions before dropping those that do not fold.
    pub synthetic_candidates: Vec<(String, bool)>,
    /// Literal and typed style rows for `theme::rows::check`.
    pub rows: Vec<Row>,
    /// Token uses left to the build by `rows`.
    pub left: Left,
    /// Reusable design scan for subsequent checks of the same expansion.
    pub design_scan: Option<DesignScan>,
    /// Opt-in framing admission census when requested via [`LowerOptions::capture_framing_census`].
    pub framing_census: Option<crate::FramingCensus>,
    /// Files and targets consulted by this run, when requested.
    pub reads: Option<LowerReads>,
    /// The task of each `timer_delays` row of the plan, in order.
    pub delays: Vec<contract_syntax::Task>,
    /// The calls that include each image and dialog that has no name, by its span and message.
    pub unnamed_calls: BTreeMap<(Span, String), Vec<Span>>,
    /// What the places share in the view that the findings are from, if it came to these.
    pub shared: Option<contract_syntax::inline::Shared>,
}

/// Inputs read during lowering, after source and manifest loading.
#[derive(Clone, Default)]
pub struct LowerReads {
    pub(crate) targets: Vec<IconTarget>,
    pub(crate) assets: Vec<AssetRead>,
}

#[derive(Clone)]
pub(crate) enum AssetRead {
    /// An app SVG can be missing when the host supplies it at run time.
    Svg(PathBuf, Option<[u8; 32]>),
    PackageIcon {
        path: PathBuf,
        root: PathBuf,
        digest: [u8; 32],
    },
    /// Fonts and sounds must still resolve to the file admitted under the app root.
    Local {
        path: PathBuf,
        resolved: PathBuf,
        digest: [u8; 32],
    },
}

pub(crate) fn digest(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

impl LowerReads {
    /// A framing census needs a fresh lowering pass for each report.
    pub fn reusable(&self, root: Option<&Path>, manifest: Option<&serde_json::Value>) -> bool {
        !crate::components_census::env_enabled()
            && self.targets == crate::icons::targets(root, manifest)
            && self.assets.iter().all(|asset| match asset {
                AssetRead::Svg(path, expected) => {
                    std::fs::read(path).ok().as_deref().map(digest) == *expected
                }
                AssetRead::PackageIcon {
                    path,
                    root,
                    digest: expected,
                } => crate::icons::read_confined(path, root)
                    .is_ok_and(|bytes| digest(&bytes) == *expected),
                AssetRead::Local {
                    path,
                    resolved,
                    digest: expected,
                } => {
                    path.canonicalize().is_ok_and(|now| now == *resolved)
                        && std::fs::read(resolved).is_ok_and(|bytes| digest(&bytes) == *expected)
                }
            })
    }
}

/// Per-compilation design/theme/icon/view state threaded explicitly through lowering and checks.
#[derive(Default)]
pub(crate) struct LowerCx {
    pub shortcut_platform: Option<&'static str>,
    pub named_host: Option<&'static str>,
    /// [`LowerOptions::every_arm`].
    pub every_arm: bool,
    pub hostless: bool,
    pub android_target: bool,
    pub ios_target: bool,
    pub web_target: bool,
    pub native_scene: bool,
    /// [`LowerOptions::spaced_views`].
    pub spaced_views: bool,
    pub reserved_routes: Option<exact_route::Table>,
    /// The alerts whose first text is their name on this target.
    pub titled_alerts: std::collections::BTreeSet<Span>,
    pub ios_hints: crate::menu_rows::IosHints,
    pub unnamed_calls: BTreeMap<(Span, String), Vec<Span>>,
    pub literals: crate::values::LiteralStyles,
    pub style_cache: std::cell::RefCell<StyleValidationCache>,
    /// Resolved icons for this design, and the targets the app ships.
    pub icons: Vec<ResolvedIcon>,
    pub icon_paths: Option<Vec<PathBuf>>,
    /// The files lowering read ([`LowerCapture::reads`]), when recorded.
    pub reads: Option<LowerReads>,
    /// The manifest's `lang`.
    pub page_language: Option<String>,
    /// The app chose the renderer that draws its controls ([`crate::drawn`]).
    pub drawn_controls: bool,
    pub activity_states: BTreeMap<String, String>,
    /// Shipped targets for the app being lowered.
    pub targets: Vec<IconTarget>,
    /// Icons named by literal sources, and whether any `symbol:` source was computed.
    pub icons_used: Vec<String>,
    pub icons_computed: bool,
    /// Whether a lowering has read the design's icons, so a name not among them is unknown.
    pub icons_read: bool,
    /// Icons declared in the design that were refused.
    pub icons_refused: Vec<String>,
    /// Package views declared for this build, by tag.
    pub declared_views: BTreeMap<String, DeclaredView>,
    /// Every token name declared by the design (prevents base-scale lookup shadowing).
    pub scale_declared: Vec<String>,
    /// Source ids of merged package designs, indexed by band.
    pub package_sources: Vec<u32>,
    /// White's lowest contrast over `AccentColor`.
    pub accent_ink: Option<forma::AccentContrast>,
    /// `AccentColor`'s lowest contrast as a link's text.
    pub accent_text: Option<forma::AccentContrast>,
    /// The first link whose text takes the link role's colour.
    pub accent_link: Option<Span>,
    /// Design snapshot for lazy `var()` token checking on carried props.
    pub var_design: Option<NotedDesign>,
    /// Roles overridden by this design (`AccentColor`, `placeholder`, …) with their spans.
    pub roles: Vec<(String, Span)>,
    /// Axes declared by this design, each with its values.
    pub axes: Vec<(String, Vec<String>)>,
    /// Synthetic token candidates collected before folding.
    pub candidates: Vec<(String, bool)>,
    /// Synthetic color literals already refused for missing tokens.
    pub refused_colors: std::collections::BTreeSet<Span>,
    /// Length, number, and other non-color tokens with distinct tuple values.
    pub measures: Vec<(String, forma::Kind, Vec<String>)>,
    /// View retention and native-param roots.
    pub retention: Option<forma::Retention>,
    /// Duration and easing tokens (`name`, `value`).
    pub motion: Vec<(String, String)>,
    /// Kinded component params as tokens.
    pub params: Vec<ParamToken>,
    /// Every component param (including bad kinds) for error display rewriting.
    pub shown: Vec<ParamToken>,
    /// Early-stop mode for design-server builds.
    pub stop: Option<StopMode>,
    /// Whether design-scan reuse and row capture are enabled.
    pub keep_design_scan: bool,
    /// Offered/captured design scan.
    pub design_scan: Option<DesignScan>,
    /// Captured grouped style rows.
    pub rows: Vec<Row>,
    /// Token uses left to the build by `rows`.
    pub left: Left,
    /// Whether to retain the opt-in framing admission census on [`LowerCapture`].
    pub capture_framing_census: bool,
    /// Collected opt-in framing admission census, populated only when requested.
    pub framing_census: Option<crate::FramingCensus>,
    /// [`LowerCapture::delays`].
    pub delays: Vec<contract_syntax::Task>,
    /// Components to expand, since a call changes the look of a button in them. Lowering
    /// stops when it finds one.
    pub apart: std::collections::BTreeSet<String>,
    /// [`LowerOptions::in_box`]. Lowering stops when it finds another.
    pub in_box: std::collections::BTreeSet<String>,
}

impl LowerCx {
    /// The named host, when this compile refuses what it lacks ([`LowerOptions::every_arm`]).
    pub(crate) fn refusing_host(&self) -> Option<&'static str> {
        self.named_host.filter(|_| !self.every_arm)
    }

    /// Build a fresh compilation context from `options`.
    pub(crate) fn from_options(options: LowerOptions) -> Self {
        Self {
            shortcut_platform: options.shortcut_platform,
            named_host: options.named_host,
            every_arm: options.every_arm,
            hostless: options.hostless,
            android_target: options.android_target,
            ios_target: options.ios_target,
            web_target: options.web_target,
            spaced_views: options.spaced_views,
            reserved_routes: options.reserved_routes,
            icon_paths: options.observe_icon_paths.then(Vec::new),
            reads: options.record_reads.then(LowerReads::default),
            declared_views: options.declared_views,
            stop: options.stop,
            keep_design_scan: options.keep_design_scan,
            design_scan: options.offered_design_scan,
            capture_framing_census: options.capture_framing_census,
            in_box: options.in_box,
            ..Self::default()
        }
    }

    /// Whether lowering stops once design retention and synthetic candidates are known.
    pub(crate) fn stops_at_retention(&self) -> bool {
        self.stop == Some(StopMode::RetentionOnly)
    }

    /// Whether lowering stops after its first refusal.
    pub(crate) fn stops_at_refusal(&self) -> bool {
        matches!(
            self.stop,
            Some(StopMode::BeforeView | StopMode::FirstRefusal)
        )
    }

    /// Whether lowering stops before the view's first element.
    pub(crate) fn stops_before_view(&self) -> bool {
        self.stop == Some(StopMode::BeforeView)
    }

    /// Drain design-server outputs into a [`LowerCapture`].
    pub(crate) fn take_capture(&mut self) -> LowerCapture {
        LowerCapture {
            icon_paths: self.icon_paths.take().unwrap_or_default(),
            reads: self.reads.take(),
            retention: self.retention.take(),
            synthetic_candidates: std::mem::take(&mut self.candidates),
            rows: std::mem::take(&mut self.rows),
            left: std::mem::take(&mut self.left),
            design_scan: self.design_scan.take(),
            framing_census: self.framing_census.take(),
            delays: std::mem::take(&mut self.delays),
            unnamed_calls: std::mem::take(&mut self.unnamed_calls),
            shared: None,
        }
    }
}

/// The grid solver's limit on the tracks of one axis (LLP 1186). A computed line is refused by
/// the solver.
const GRID_TRACKS: u32 = 4096;

fn check_extent(row: StyleId, text: &str) -> Result<(), StyleValueError> {
    let placement = matches!(row, StyleId::GridColumn | StyleId::GridRow);
    match placement.then(|| GridPlacement::parse(text)).flatten() {
        Some(placed) if placement_extent(&placed) > GRID_TRACKS => {
            Err(StyleValueError::BadGridPlacement { style: row })
        }
        _ => Ok(()),
    }
}

/// The viewport used to check and lay out the first frame, in points.
pub const LINT_VIEWPORT: (f32, f32) = (390., 844.);

/// The largest font size, in pixels (`exact_core::style_ir::range::FONT_SIZE_END`).
const FONT_SIZE_END: f32 = 3_355_443.;
/// The largest binary32 number of pixels that the engine's sixty-fourths hold in 32 bits.
const LENGTH_END: f32 = 33_554_430.;

/// The largest percentage whose hundredths the engine holds in 32 bits.
pub(crate) const PERCENT_END: f64 = 21_474_836.47;

/// Whether the engine makes sixty-fourths of a `rem` or an `em` in `row` when it computes the
/// style, and holds a percentage there in hundredths. Other rows keep the number as written.
fn resolved_length(row: StyleId) -> bool {
    use StyleId::*;
    matches!(
        row,
        Width
            | Height
            | MinWidth
            | MinHeight
            | MaxWidth
            | MaxHeight
            | FlexBasis
            | PaddingTop
            | PaddingRight
            | PaddingBottom
            | PaddingLeft
            | PaddingInlineStart
            | PaddingInlineEnd
            | MarginTop
            | MarginRight
            | MarginBottom
            | MarginLeft
            | MarginInlineStart
            | MarginInlineEnd
            | Top
            | Right
            | Bottom
            | Left
            | InsetInlineStart
            | InsetInlineEnd
            | ScrollMarginTop
            | ScrollMarginRight
            | ScrollMarginBottom
            | ScrollMarginLeft
            | ScrollPaddingTop
            | ScrollPaddingRight
            | ScrollPaddingBottom
            | ScrollPaddingLeft
            | LetterSpacing
            | TextUnderlineOffset
    )
}

/// Whether a length in `row` ends at [`LENGTH_END`].
pub(crate) fn ends_at_length(row: StyleId) -> bool {
    use StyleId::*;
    resolved_length(row)
        || matches!(
            row,
            RowGap
                | ColumnGap
                | LineHeight
                | BorderWidthTop
                | BorderWidthRight
                | BorderWidthBottom
                | BorderWidthLeft
        )
}

/// Refuse a value that `probe` holds in `row` and the engine does not: the app would not start.
pub(crate) fn check_range(row: StyleId, probe: &StyleProps) -> Result<(), StyleValueError> {
    use StyleId::*;
    let end = match row {
        FontWeight if (1..=1000).contains(&probe.font_weight) => return Ok(()),
        FontWeight => return Err(StyleValueError::OutOfRange { style: row }),
        FontSize => FONT_SIZE_END,
        row if ends_at_length(row) => LENGTH_END,
        _ => return Ok(()),
    };
    let pixels = match (probe.relative.get(row), probe.get(row)) {
        // The size of the root, and of an element that follows it, is the reader's. A browser's
        // own is 16 pixels.
        (Some((Unit::Rem | Unit::Em, n)), _) => n.abs() * MEDIUM,
        (Some((unit @ (Unit::FontMath(_) | Unit::Viewport(_)), n)), _) => {
            let env = Env {
                viewport_width: LINT_VIEWPORT.0,
                viewport_height: LINT_VIEWPORT.1,
                ..Env::default()
            };
            let px = unit.px(n, MEDIUM, MEDIUM, 1., &env);
            if matches!(row, FontSize | LineHeight) {
                px.max(0.)
            } else {
                px.abs()
            }
        }
        // These rows hold any number of pixels.
        _ if resolved_length(row) => return Ok(()),
        (None, RowValue::Number(n)) => n as f32,
        (None, RowValue::LineHeight(exact_kernel_style::LineHeight::Length(n))) => n,
        _ => return Ok(()),
    };
    if pixels > end {
        return Err(StyleValueError::OutOfRange { style: row });
    }
    Ok(())
}

/// Paint reads a calculated corner against its box and viewport. A bare
/// font unit and the display corner have their own paint operations.
fn check_length(row: StyleId, probe: &StyleProps) -> Result<(), StyleValueError> {
    use exact_kernel_style::style::offset;
    use exact_kernel_style::Dimension;
    use StyleId::*;
    let expected = match row {
        BorderRadiusTopLeft | BorderRadiusTopRight | BorderRadiusBottomLeft | BorderRadiusBottomRight
            if matches!(probe.get(row), RowValue::Dimension(d) if !offset::taken(&d)
                    && !matches!(&d, Dimension::Compare(c) if c.reads_display_corner()))
                && probe.relative.get(row).is_none() =>
            "a radius such as `1rem`, or a calculation in px, percentages and viewport lengths such as `max(8px, 2vw)`",
        BorderWidthTop | BorderWidthRight | BorderWidthBottom | BorderWidthLeft
            if matches!(probe.relative.get(row), Some((Unit::Viewport(_), _))) =>
            "a width in px, em or rem, such as `2px`",
        ScrollPaddingTop | ScrollPaddingRight | ScrollPaddingBottom | ScrollPaddingLeft
            if matches!(probe.get(row), RowValue::Dimension(d @ Dimension::Compare(_)) if d.has_percent()) =>
            "a percentage plus a length in px, such as `calc(10% + 2px)`, or a comparison of lengths such as `max(8px, 2vw)`",
        _ => return Ok(()),
    };
    Err(StyleValueError::WrongKind {
        style: row,
        expected,
    })
}

/// The number of a percentage, with or without space around it.
pub(crate) fn percentage(value: &StyleValue) -> Option<f64> {
    match value {
        StyleValue::Percent(n) => Some(*n),
        StyleValue::Text(text) => exact_num::css_f64(text.trim_ascii().strip_suffix('%')?),
        _ => None,
    }
}

fn check_percentage(row: StyleId, value: &StyleValue) -> Result<(), StyleValueError> {
    match percentage(value) {
        Some(n) if resolved_length(row) && n.abs() > PERCENT_END => {
            Err(StyleValueError::OutOfRange { style: row })
        }
        _ => Ok(()),
    }
}

/// The fewest tracks of one axis that hold an item, however many of them the container's template
/// gives.
fn placement_extent(GridPlacement { start, end }: &GridPlacement) -> u32 {
    use GridLine::*;
    // A line and how far it is from its own edge of the explicit grid, or a span.
    let line = |line: &GridLine| match line {
        Line(n) | NamedLine(_, n) if *n != 0 => Some((*n, u32::from(n.unsigned_abs()) - 1)),
        _ => None,
    };
    let span = |line: &GridLine| match line {
        Span(n) | NamedSpan(_, n) => u32::from(*n).max(1),
        _ => 1,
    };
    match (line(start), line(end)) {
        (Some((a, from)), Some((b, to))) if a != b => from.max(to),
        (Some((a, from)), _) if a > 0 => from + span(end),
        (Some((_, from)), _) => from.max(span(end)),
        (None, Some((b, to))) if b > 0 => to.max(span(start)),
        (None, Some((_, to))) => to + span(start),
        (None, None) => span(start).max(span(end)),
    }
}

/// Both the compiler and a host projecting a compiled plan need these style grammars.
pub fn link_style_grammars() {
    exact_kernel_style::style::link_backdrop_filter();
    exact_kernel_style::style::link_segments();
    exact_kernel_style::style::link_wide_colors();
    exact_kernel_style::timeline::link();
}

/// Only the kernel's row grammar is independent of the node's fonts and scope.
#[derive(Default)]
pub(crate) struct StyleValidationCache {
    probe: Option<StyleProps>,
    numbers: HashSet<(StyleId, u64)>,
    strings: HashMap<StyleId, HashSet<Box<str>>>,
}

impl StyleValidationCache {
    pub(crate) fn check(
        &mut self,
        row: StyleId,
        value: &StyleValue,
        web: bool,
    ) -> Result<(), StyleValueError> {
        let probe = self.probe.get_or_insert_with(|| {
            link_style_grammars();
            StyleProps::default()
        });
        match value {
            StyleValue::Number(n) => {
                let key = (row, n.to_bits());
                if !self.numbers.contains(&key) {
                    #[cfg(test)]
                    STYLE_PROBES.set(STYLE_PROBES.get() + 1);

                    probe.set_dynamic(row, value)?;
                    check_extent(row, &n.to_string())?;
                    check_range(row, probe)?;
                    self.numbers.insert(key);
                }
            }
            StyleValue::Text(text) => {
                let valid = self.strings.entry(row).or_default();
                if !valid.contains(text.as_ref()) {
                    match exact_kernel_style::style::offset::check(row, value) {
                        Some(calculated) => calculated?,
                        None => probe.set_dynamic(row, value)?,
                    }
                    if !web {
                        check_length(row, probe)?;
                    }
                    check_extent(row, text)?;
                    check_percentage(row, value)?;
                    check_range(row, probe)?;
                    valid.insert(text.as_ref().into());
                }
            }
            StyleValue::Percent(_) => {
                probe.set_dynamic(row, value)?;
                check_percentage(row, value)?;
                check_range(row, probe)?;
            }
            _ => probe.set_dynamic(row, value)?,
        }
        Ok(())
    }
}

#[cfg(test)]
std::thread_local! {
    pub(crate) static STYLE_PROBES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
