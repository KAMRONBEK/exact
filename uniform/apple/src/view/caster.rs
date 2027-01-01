//! The `drop-shadow()` of a box with something that scrolls in it. A mask of what shows would have to be made
//! again at each step, so the layer of the box's view casts this one, as in UIKit's own drawing.
use super::Surface;
use exact_painted::Cast;
use exact_scene::{BoxShadow, Paint, Snapshot};
use exact_uniform::Scheme;
use objc2_core_foundation::CGSize;
use objc2_core_graphics::CGColor;

/// The shadow that a box casts of all that it shows. UIKit's host takes one.
fn shadow_of(scene: &Snapshot, node: u32) -> Option<Cast> {
    scene.row::<BoxShadow>(node)?;
    exact_painted::casts(scene, node).into_iter().next()
}

/// The boxes that have such a shadow of what one of `scrollers` holds. What is in an opaque box changes nothing
/// of its outline, so that casts a mask's shadow.
pub(super) fn casters(scene: &Snapshot, scrollers: &[u32]) -> Vec<u32> {
    if scene.rows::<BoxShadow>().is_empty() {
        return vec![];
    }
    let shows_through = |node: &u32| {
        let paint = scene.row::<Paint>(*node);
        paint.is_none_or(|(row, _)| row.background_light & row.background_dark & 255 != 255)
    };
    let around = scrollers.iter().flat_map(|scroller| {
        std::iter::successors(Some(*scroller), |node| scene.parent(*node)).take_while(shows_through)
    });
    around
        .filter(|node| shadow_of(scene, *node).is_some())
        .collect()
}

impl Surface {
    /// Has the layer of the view cast the shadow of the part's top, or none.
    pub(super) fn cast(&mut self, scene: &Snapshot, top: Option<u32>, scheme: Scheme) {
        let cast = top.and_then(|top| shadow_of(scene, top));
        if cast.is_none() && !self.casts {
            return;
        }
        self.casts = cast.is_some();
        let Some(cast) = cast else {
            return self.whole.setShadowOpacity(0.);
        };
        let colour = cast.colours[usize::from(scheme == Scheme::Dark)];
        let [red, green, blue, alpha] = colour.to_be_bytes().map(|part| f32::from(part) / 255.);
        let [x, y] = cast.offset.map(f64::from);
        let full = CGColor::new_srgb(red.into(), green.into(), blue.into(), 1.);
        self.whole.setShadowColor(Some(&full));
        self.whole.setShadowOpacity(alpha);
        self.whole.setShadowOffset(CGSize::new(x, y));
        self.whole.setShadowRadius(cast.deviation.into());
    }
}
