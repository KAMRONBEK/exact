//! Android's sp, as the device converts it (LLP 1115.001 D4). From Android
//! 14, a font scale above 1 no longer multiplies every size: the platform's
//! `FontScaleConverter` maps each sp size to dp along a curve that grows
//! small text more than large, so at a font scale of 2 a 16 sp body is
//! 28 dp and a 28 sp headline 37 dp, not 32 and 56
//! ([`TypedValue.applyDimension`](https://developer.android.com/reference/android/util/TypedValue#applyDimension(int,%20float,%20android.util.DisplayMetrics))).
//! Compose converts a `TextUnit` the same way.
//!
//! The Android reader samples that conversion at the font scale the person
//! chose and reports the points; [`set_reported`] keeps them, and
//! [`scaled`] reads a Material size through them. A process with no report
//! (every other host, and Android below 14, whose conversion is linear)
//! scales linearly, as CSS scales a `rem`. One device per process, so one
//! table, as the reported colours are (`roles::set_reported`).
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::RwLock;

/// The reported conversion: `(sp, dp)` pairs, sp strictly rising, each
/// finite and positive. Empty when no host reported one.
static REPORTED: RwLock<Vec<(f32, f32)>> = RwLock::new(Vec::new());

/// How many times the reported conversion has changed. A kernel applies
/// the conversion it last saw and re-resolves its text styles at its next
/// commit after the generation moved (`txn::relative`).
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The size CSS's `medium` is in sp: the body text a font scale converts
/// to the root font size.
const BODY: f32 = 16.0;

/// The reported conversion's generation.
pub fn generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}

/// Replace the reported conversion with `points` (`(sp, dp)` pairs); the
/// generation after, which moves only when the table changes. A table that
/// is not a conversion (a size that is not finite and positive, sp that do
/// not rise, dp that fall) is refused whole and the last one kept, as is a
/// lock another thread poisoned. An empty table withdraws the report.
pub fn set_reported(points: &[(f32, f32)]) -> Result<u64, String> {
    let valid = points
        .iter()
        .all(|&(sp, dp)| sp.is_finite() && sp > 0.0 && dp.is_finite() && dp > 0.0)
        && points
            .windows(2)
            .all(|w| w[0].0 < w[1].0 && w[0].1 <= w[1].1);
    if !valid {
        return Err(format!("text sizes {points:?} refused"));
    }
    let mut table = REPORTED
        .write()
        .map_err(|_| "text sizes: poisoned".to_owned())?;
    if table.as_slice() != points {
        *table = points.to_vec();
        GENERATION.fetch_add(1, Ordering::AcqRel);
    }
    Ok(generation())
}

/// What `sp` converts to in dp under the reported conversion: between two
/// points, the line between them; below the first, the line from zero; past
/// the last, the last point's ratio, as `FontScaleConverterImpl` reads its
/// own table. `None` when no host reported one.
pub fn reported_dp(sp: f32) -> Option<f32> {
    let table = REPORTED.read().ok()?;
    let (&first, &last) = (table.first()?, table.last()?);
    Some(convert(&table, first, last, sp))
}

fn convert(table: &[(f32, f32)], first: (f32, f32), last: (f32, f32), sp: f32) -> f32 {
    if sp <= 0.0 || !sp.is_finite() {
        return sp;
    }
    if sp >= last.0 {
        return sp * last.1 / last.0;
    }
    let i = table.partition_point(|&(s, _)| s < sp);
    let (lo, hi) = if i == 0 {
        ((0.0, 0.0), first)
    } else {
        (table[i - 1], table[i])
    };
    if hi.0 == sp {
        return hi.1;
    }
    lo.1 + (hi.1 - lo.1) * (sp - lo.0) / (hi.0 - lo.0)
}

/// A Material size of `sp` at the root font size `root`: the device's
/// conversion of it, times the root over the device's conversion of the
/// 16 sp body, so that a root the device reported reads each size as
/// Android draws it, and a root an app or a drive set in its place scales
/// those sizes by its share of the device's. With no reported conversion,
/// `sp` times the root over 16: the linear scale.
pub fn scaled(sp: f32, root: f32) -> f32 {
    let Ok(table) = REPORTED.read() else {
        return sp * root / BODY;
    };
    let (Some(&first), Some(&last)) = (table.first(), table.last()) else {
        return sp * root / BODY;
    };
    let body = convert(&table, first, last, BODY);
    convert(&table, first, last, sp) * root / body
}

#[cfg(test)]
mod tests {
    use super::convert;

    /// Android 14's table for a font scale of 2 (`FontScaleConverterFactory`).
    const TWO: [(f32, f32); 9] = [
        (8.0, 16.0),
        (10.0, 20.0),
        (12.0, 24.0),
        (14.0, 26.0),
        (18.0, 30.0),
        (20.0, 34.0),
        (24.0, 36.0),
        (30.0, 38.0),
        (100.0, 100.0),
    ];

    fn dp(sp: f32) -> f32 {
        convert(&TWO, TWO[0], TWO[8], sp)
    }

    /// Between points the conversion is the line between them, below the
    /// first the line from zero, past the last the last point's ratio: the
    /// numbers a TextView at a font scale of 2 measures.
    #[test]
    fn a_reported_table_converts_as_android_reads_it() {
        assert_eq!(dp(16.0), 28.0, "body");
        assert_eq!(dp(22.0), 35.0, "title-large");
        assert!((dp(28.0) - 37.333_336).abs() < 1e-4, "headline-medium");
        assert_eq!(dp(12.0), 24.0, "on a point");
        assert_eq!(dp(4.0), 8.0, "below the first");
        assert_eq!(dp(200.0), 200.0, "past the last");
        assert_eq!(dp(0.0), 0.0);
    }
}
