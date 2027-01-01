//! How far a pull to refresh is, in every window (LLP 1271.005 D16).

/// How far the sign comes down before a release refreshes, in layout pixels.
const REACH: f32 = 64.;
/// The sign follows at half the travel, so that the end of a long scroll does not reach it.
const DRAG: f32 = 0.5;

/// The travel of a finger since its pull began, in layout pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Travel(f32);

impl Travel {
    /// A pull that went back is none, and its travel scrolls again.
    pub fn plus(self, down: f32) -> Option<Self> {
        let travel = self.0 + down;
        (travel > 0.).then_some(Self(travel))
    }

    /// How far the sign is out. From 1 on, a release refreshes.
    pub fn part(self) -> f32 {
        self.0 * DRAG / REACH
    }

    /// Where the top of a sign of this height lies above or below the top of its scroller.
    pub fn place(part: f32, height: f32) -> f32 {
        const REST: f32 = 12.;
        (height + REST) * part - height
    }
}
