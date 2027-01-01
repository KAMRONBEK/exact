//! A translation or corner radius that reads the viewport or the box.
use super::{PaintField, PaintOp, PaintValue};

type Read = fn([u32; 2], [f32; 2], [f32; 2]) -> Option<[f32; 2]>;

/// The math table of a product, or of the process that loads a plan.
pub trait OffsetReader {
    /// x and y in px, for a viewport and a box of these sizes.
    fn read(ids: [u32; 2], viewport: [f32; 2], size: [f32; 2]) -> Option<[f32; 2]>;
}

/// A calculated `translate`.
#[derive(Clone, Copy, Debug)]
pub struct Offset {
    ids: [u32; 2],
    read: Read,
}

impl PartialEq for Offset {
    fn eq(&self, other: &Self) -> bool {
        self.ids == other.ids
    }
}

impl Offset {
    fn at(&self, viewport: [f32; 2], size: [f32; 2]) -> Option<[f32; 2]> {
        (self.read)(self.ids, viewport, size)
    }
}

/// Which calculation gives a `translate`, if any, for a host that plays its transition. It has no
/// size in a product without one, and else four bytes, which the records of a host have free.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Calculation(#[cfg(exact_translate_math)] Option<core::num::NonZeroU32>);

impl Calculation {
    /// Whether this is the calculation `before`, so that only the viewport or the box changed.
    pub fn stays(self, before: Self) -> bool {
        #[cfg(exact_translate_math)]
        return self.0.is_some() && self == before;
        #[cfg(not(exact_translate_math))]
        {
            let _ = before;
            false
        }
    }
}

impl super::PaintInputs<'_> {
    pub fn calculation(&self) -> Calculation {
        #[cfg(exact_translate_math)]
        return Calculation(self.offset.and_then(|offset| {
            // Past 65,535 calculations a resize plays the transition, as in a browser.
            let [x, y] = offset.ids.map(|id| u16::try_from(id).ok());
            core::num::NonZeroU32::new(u32::from(x?) << 16 | u32::from(y?))
        }));
        #[cfg(not(exact_translate_math))]
        Calculation()
    }
}

impl PaintOp {
    /// A percentage in one radius takes the width for x and the height for y.
    pub fn corner_math<R: OffsetReader>(corner: u8, id: u32) -> Self {
        Self::new(
            PaintField::Corner(corner),
            PaintValue::Math([id; 2]),
            |out, ids, [i, _], basis| {
                let viewport = basis.core.viewport().unwrap_or_default();
                if let Some(pair) = R::read(ids, viewport, basis.size) {
                    out.corners[i as usize] = pair.map(|n| n.max(0.));
                    out.corners_written = true;
                    out.concentric.watch();
                }
            },
        )
    }

    pub fn translate_math<R: OffsetReader>(ids: [u32; 2]) -> Self {
        Self::new(
            PaintField::Translate,
            PaintValue::Math(ids),
            |out, ids, _, basis| {
                let viewport = basis.core.viewport().unwrap_or_default();
                let offset = Offset { ids, read: R::read };
                out.translate = offset.at(viewport, basis.size);
                #[cfg(exact_translate_math)]
                {
                    out.offset = Some(offset);
                }
            },
        )
    }
}
