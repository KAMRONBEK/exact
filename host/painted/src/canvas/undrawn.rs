//! The bounds of a path the recorder records, and how it places a picture
//! the paint walk rasterised itself.
use super::*;

/// The bounds of a path's points (control points included).
pub(super) fn path_bounds(ops: &[PathOp]) -> Option<Rect4> {
    let mut b: Option<(f32, f32, f32, f32)> = None;
    let mut add = |x: f32, y: f32| {
        b = Some(match b {
            None => (x, y, x, y),
            Some((a, c, d, e)) => (a.min(x), c.min(y), d.max(x), e.max(y)),
        })
    };
    for op in ops {
        match *op {
            PathOp::Move(x, y) | PathOp::Line(x, y) => add(x, y),
            PathOp::Cubic(a, c, d, e, f, g) => {
                add(a, c);
                add(d, e);
                add(f, g);
            }
            PathOp::Close => {}
        }
    }
    b.map(|(x0, y0, x1, y1)| (x0, y0, x1 - x0, y1 - y0))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What the paint walk rasterises itself reaches the reader as a picture
    /// at its own transform; the default body this replaced dropped it.
    #[test]
    fn an_island_is_recorded_as_a_picture_in_its_transform() {
        let dst = (10., 20., 31., 17.);
        let record = |ts: Transform, mode: u8| {
            let mut r = Recorder::new();
            r.island_image(Arc::new(Pixmap::new(31, 17).unwrap()), dst, ts, mode);
            r.ops
        };
        let placed = |ops: &[u32]| {
            let want = [dst.0, dst.1, dst.2, dst.3].map(f32::to_bits);
            // Alone in its rectangle it is the rounded picture op, its `dst` first.
            ops.windows(6)
                .any(|w| (w[0] == IMAGE || w[0] == IMAGE_RRECT) && w[2..] == want)
        };
        let ops = record(Transform::identity(), 0);
        assert!(placed(&ops), "{ops:?}");
        // The walk asks before it makes a text stroke's band.
        assert!(Recorder::new().supports_island_image());
        assert_ne!(ops, record(Transform::from_translate(12.0, 9.0), 0));
        // A blended island is placed after the blend word that names its mode,
        // and the next picture draws normally.
        let starts = |ops: &[u32]| {
            let mut at = 0;
            let mut starts = Vec::new();
            while at < ops.len() {
                starts.push(at);
                at = stream::end(ops, at).unwrap();
            }
            starts
        };
        let blended = |ops: &[u32]| {
            starts(ops)
                .into_iter()
                .find(|&at| ops[at] == picture::IMAGE_BLEND)
        };
        let ops = record(Transform::identity(), 1);
        assert!(placed(&ops));
        let at = blended(&ops).expect("a blend word");
        assert_eq!(ops[at + 1], 1);
        assert!(matches!(ops[at + 2], IMAGE | IMAGE_RRECT));
        assert_eq!(blended(&record(Transform::identity(), 0)), None);
    }
}
