//! What another application drags over a window that paints itself (LLP 1263.003 D1).
use super::*;
use crate::paint::Target;
use exact_core_engine::drag::{DropReceiver, FileDrag};

impl<C: Calls, H: Http> Host<C, H> {
    /// The elements at a point of the frame that hear a drag, the innermost first. Each has the
    /// point in the window and in its own box, as `clientX` and `offsetX` give it. Empty until a
    /// frame has places ([`Self::keep_places`]).
    pub fn drop_path(&self, hit: (f32, f32), (x, y): (f32, f32)) -> Vec<(DropReceiver, [f64; 4])> {
        let Some(frame) = self.presented() else {
            return Vec::new();
        };
        let (px, py) = (hit.0.floor() as i32, hit.1.floor() as i32);
        let ignored = |node| (self.companion.node(node)).is_some_and(|m| m.pointer_ignored);
        let mut places = frame.places.iter().enumerate();
        let top = places.rfind(|(at, place)| {
            place.covers(px, py) && frame.shows(Target::Place(*at), px, py) && !ignored(place.node)
        });
        // A dialog shields the page below it.
        let top = top.map(|(_, place)| place.node).filter(|&n| !self.inert(n));
        let around = std::iter::successors(top, |&node| self.snapshot.parent(node));
        let heard = around.filter_map(|node| {
            let receiver = self.engine.drop_receiver(node)?;
            let mut places = frame.places.iter().enumerate();
            let (at, place) = places.find(|(_, place)| place.node == node)?;
            let [dx, dy] = frame.corner(Target::Place(at), place.rect).offset(x, y);
            Some((receiver, [x, y, dx, dy].map(f64::from)))
        });
        heard.collect()
    }

    /// Start a drag of `kind`, as [`exact_core_engine::CoreEngine::begin_outside`] names it.
    pub fn begin_drop(&self, kind: &'static str) -> Option<FileDrag> {
        self.engine.begin_outside(kind)
    }

    /// Tell the elements in `path` of the drag, and those that it left.
    pub fn preview_drop(
        &mut self,
        drag: &mut FileDrag,
        path: &[(DropReceiver, [f64; 4])],
        select: impl FnMut(&str) -> Option<&'static str>,
    ) -> Result<(), String> {
        self.engine.preview_outside(drag, path, select)?;
        self.settle()
    }

    /// End a drag on `receiver`. `None` says that its files or its text could not be read.
    pub fn drop_on(
        &mut self,
        drag: FileDrag,
        receiver: &DropReceiver,
        point: [f64; 4],
        data: Option<&str>,
    ) -> Result<bool, String> {
        let taken = self.engine.drop_files(drag, receiver, point, data)?;
        self.settle()?;
        Ok(taken)
    }

    /// Whether the app hears that a drop on `receiver` failed.
    pub fn hears_failed_drop(&self, receiver: &DropReceiver) -> bool {
        self.engine.hears_failed_drop(receiver)
    }
}
