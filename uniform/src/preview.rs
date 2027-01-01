//! What a finger that goes Back shows: the page that it moves over the one beneath. Each is drawn once, into a
//! texture, and from then on only that moves (LLP 1172.023.007 D17).
use crate::{Copier, Whole, copy::PREVIEW, render::destroy};
use exact_gpu_device::{Frame, Handle, Size, TextureView};

/// How a page shows, in device pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Card {
    /// How large it is drawn around `pivot`, from the left top of its box, and how far it is moved then.
    pub scale: f32,
    pub pivot: [f32; 2],
    pub by: [f32; 2],
    pub opaque: f32,
    /// Of its corners, before it is scaled.
    pub radius: f32,
    /// A line inside its edge: how wide, how white and how opaque it is.
    pub line: [f32; 3],
    /// How dark it all is.
    pub dim: f32,
    /// The colour behind what it draws. That of the page beneath is around it too.
    pub ground: [f32; 3],
}

/// It has two pages, first the one beneath.
impl Copier {
    pub fn has_page(&self, page: usize) -> bool {
        self.pages[page].is_some()
    }

    /// Gives what to draw a page into, which is at `edges`, for a target of `size`.
    pub fn page(
        &mut self,
        frame: &mut Frame,
        page: usize,
        size: Size,
        edges: [f32; 4],
    ) -> Handle<TextureView> {
        self.create(frame);
        let before = self.pages[page].map(|(made, _)| made);
        let index = self.made(frame, before, size, 1 + page);
        self.pages[page] = Some(((index, size), edges));
        Handle::new(index, 1)
    }

    /// Draws a page that it has as `card` says, in `clip` and, if it stays `inside`, only where its own box is.
    pub fn show_page(
        &self,
        whole: &mut Whole,
        page: usize,
        card: &Card,
        clip: [i32; 4],
        inside: bool,
    ) {
        let Some(((index, size), edges)) = self.pages[page] else {
            return;
        };
        let ([x, y], [right, down]) = (card.pivot, card.by);
        let [line, grey, ink] = card.line;
        let [red, green, blue] = card.ground;
        let numbers = [
            [size.width as f32, size.height as f32, x, y],
            [right, down, card.scale, card.radius],
            [line, grey, ink, card.opaque],
            edges,
            clip.map(|edge| edge as f32),
            [red, green, blue, f32::from(page == 0)],
            [card.dim, f32::from(inside), 0., 0.],
        ];
        self.write(whole.frame(), 1 + page, numbers.as_flattened());
        whole.put(self.draw(PREVIEW, index), index);
    }

    /// Lets go of both pages.
    pub fn end_pages(&mut self, frame: &mut Frame) {
        for ((index, _), _) in self.pages.iter_mut().filter_map(Option::take) {
            destroy(frame, index);
        }
    }
}
