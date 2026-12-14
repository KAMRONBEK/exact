//! Material's type scale read through Android's sp conversion (LLP 1115.001
//! D4, `exact_kernel::style::sp`): a binary of its own, because the metric
//! column and the reported conversion are the process's. One test, so
//! nothing else reads a text style while the conversion moves.
use exact_kernel::style::{metrics, sp};
use exact_kernel::{Kernel, LineHeight, StyleId};
use exact_runner::{DataError, DataSource, Runner};

struct NoData;
impl DataSource for NoData {
    fn query(
        &mut self,
        source: &str,
        _: &[exact_plan::Value],
    ) -> Result<exact_plan::Value, DataError> {
        Err(DataError::UnknownSource(source.into()))
    }
}

/// What a font scale of 2 converts on Android 14 and later, at the reader's
/// samples (`Device.SP_SAMPLES`), as `TypedValue.applyDimension` gives it.
const TWO: [(f32, f32); 17] = [
    (8., 16.),
    (10., 20.),
    (11., 22.),
    (12., 24.),
    (14., 26.),
    (16., 28.),
    (18., 30.),
    (20., 34.),
    (22., 35.),
    (24., 36.),
    (28., 37.333_336),
    (30., 38.),
    (32., 39.771_43),
    (36., 43.314_285),
    (45., 51.285_713),
    (57., 61.914_284),
    (100., 100.),
];

const APP: &str = r#"component App
  view
    column
      text "Inbox" role="heading" aria-level=1 testId="h1"
      text "Today" role="heading" aria-level=3 testId="h3"
      text "Three new messages" testId="body"
"#;

fn font_size(r: &Runner<NoData>, id: &str) -> f32 {
    let key = r.kernel().find_by_test_id(id)[0];
    r.kernel()
        .node_by_key(key)
        .unwrap()
        .computed_row(StyleId::FontSize, |s| s.font_size)
}

fn line_height(r: &Runner<NoData>, id: &str) -> f32 {
    let key = r.kernel().find_by_test_id(id)[0];
    match r
        .kernel()
        .node_by_key(key)
        .unwrap()
        .computed_row(StyleId::LineHeight, |s| s.line_height)
    {
        LineHeight::Number(n) => n as f32 * font_size(r, id),
        LineHeight::Length(n) => n,
        other => panic!("{id}: {other:?}"),
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

/// At a font scale of 2 a heading is the size Android draws its sp in, not
/// the root's share of it: a 28 sp headline is 37.3 dp, where 28 × 28 / 16
/// would be 49, and the 16 sp body is the root, 28. A conversion that moves
/// while the root stays is applied by telling the same root again; a
/// withdrawn one scales linearly again.
#[test]
fn material_text_styles_read_the_reported_sp_conversion() {
    metrics::set_column(metrics::Column::Material);
    let plan = contract::compile(APP).unwrap();
    let mut r = Runner::boot(
        plan,
        NoData,
        Kernel::with_monospace(),
        Default::default(),
        "/",
    )
    .unwrap();
    let (h1, h3) = (font_size(&r, "h1"), font_size(&r, "h3"));
    assert_eq!(
        (h1, h3),
        (28.0, 22.0),
        "Material's 28 and 22 sp at a scale of 1"
    );

    sp::set_reported(&TWO).unwrap();
    assert!(r.kernel().text_sizes_stale());
    r.set_root_font_size(28.0).unwrap();
    assert!(
        !r.kernel().text_sizes_stale(),
        "the root's commit applied it"
    );
    assert_eq!(font_size(&r, "body"), 28.0);
    let h1 = font_size(&r, "h1");
    assert!(near(h1, 37.333), "headline at 2.0: {h1}");
    assert!(near(font_size(&r, "h3"), 35.0), "title-large at 2.0");
    // Its line height is sp too: 36 sp converts to 43.3, not 36 / 28 × 37.3.
    let line = line_height(&r, "h1");
    assert!(near(line, 43.314), "headline line height: {line}");

    // The same root under a steeper conversion: nothing else commits it.
    let mut steeper = TWO;
    steeper[10].1 = 38.0;
    sp::set_reported(&steeper).unwrap();
    assert!(r.set_root_font_size(28.0).unwrap().is_some());
    assert!(near(font_size(&r, "h1"), 38.0));
    assert!(
        r.set_root_font_size(28.0).unwrap().is_none(),
        "applied once"
    );

    // Withdrawn: Material's size times the root over 16 again.
    sp::set_reported(&[]).unwrap();
    assert!(r.set_root_font_size(28.0).unwrap().is_some());
    assert_eq!(font_size(&r, "h1"), 28.0 * 28.0 / 16.0);

    // A table that is no conversion is refused and the last one kept.
    assert!(sp::set_reported(&[(16.0, 28.0), (12.0, 24.0)]).is_err());
    assert!(sp::set_reported(&[(16.0, f32::NAN)]).is_err());
    assert_eq!(sp::reported_dp(16.0), None);
    metrics::set_column(metrics::Column::Web);
}
