//! What of the last frame a frame shows again, if only moved (LLP 1172.023.007 D17). A scroll changes
//! few of the pixels of a screen. The others are copied, which takes a GPU less than to draw them.
use crate::{
    lower::{Corners, Group, Placed, base, placed_in},
    render::Renderer,
    tiles::Tiles,
};
use exact_gpu_device::Size;

/// A part of a frame that shows what the frame before does, at `by` pixels right and down of there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Again {
    pub by: [i32; 2],
    /// The left, top, right and bottom of it in the later frame.
    pub clip: [i32; 4],
}

impl Again {
    /// Whether a frame of this size shows what the one before does, everywhere.
    pub fn is_all(&self, size: Size) -> bool {
        (self.by, self.clip) == ([0; 2], screen(size))
    }
}

/// Where a page is in a frame. Every drawing of a page has a number of its own, so two that have the
/// same show the same.
pub struct Stand {
    drawing: u64,
    placed: Vec<Placed>,
    /// Each chunk that shows, where, and whether it has the picture that it shows.
    shown: Vec<(usize, [f32; 4], bool)>,
}

/// A page in a frame, and in the frame before if it is there.
pub struct Stood<'a> {
    pub page: &'a Tiles,
    pub now: &'a Stand,
    pub was: Option<&'a Stand>,
}

impl Tiles {
    /// Where the page is when it is moved by `at` and shows only in `clip`, in a frame of `size`.
    pub fn stand(
        &self,
        size: Size,
        at: [i32; 2],
        clip: [i32; 4],
        scrolled: impl Fn(u32) -> [i32; 2],
    ) -> Stand {
        let placed = placed_in(&self.renderer.groups, base(at, clip), scrolled);
        let shown = self.renderer.shown(sides(size), &placed);
        Stand {
            drawing: self.renderer.drawing,
            placed,
            shown,
        }
    }
}

/// The largest box of a frame that the one before has, if copying it is worth a pass. `gone` were only in
/// that one.
pub fn again(size: Size, pages: &[Stood], gone: &[&Stand]) -> Option<Again> {
    // How far what covers the most of the screen has moved.
    let mut moved: Vec<([f32; 2], f32)> = vec![];
    for Stood { page, now, was } in pages {
        let Some(was) = was.filter(|was| was.drawing == now.drawing) else {
            continue;
        };
        for (chunk, shown, _) in &now.shown {
            let group = page.renderer.chunks[*chunk].group;
            let by = by(&now.placed[group], &was.placed[group]);
            if by == [0.; 2] {
                continue;
            }
            let pixels = (shown[2] - shown[0]) * (shown[3] - shown[1]);
            match moved.iter_mut().find(|(other, _)| *other == by) {
                Some((_, all)) => *all += pixels,
                None => moved.push((by, pixels)),
            }
        }
    }
    let most = moved.into_iter().max_by(|a, b| a.1.total_cmp(&b.1));
    let least = area(screen(size)) / 4;
    let mut best = None;
    for by in most.map(|(by, _)| by).into_iter().chain([[0.; 2]]) {
        let mut same = Same::new(size, by);
        gone.iter().for_each(|was| same.leave_was(was));
        pages.iter().for_each(|page| same.page(page));
        if area(same.left) > best.map_or(least, |best: Same| area(best.left)) {
            best = Some(same);
        }
        // What stands still is seldom more than what moved.
        if best.is_some_and(|best| area(best.left) > 2 * least) {
            break;
        }
    }
    best.map(|Same { by, left, .. }| Again {
        by: by.map(|by| by as i32),
        clip: left,
    })
}

fn sides(size: Size) -> [f32; 2] {
    [size.width as f32, size.height as f32]
}

fn screen(size: Size) -> [i32; 4] {
    [0, 0, size.width as i32, size.height as i32]
}

fn by(now: &Placed, was: &Placed) -> [f32; 2] {
    [0, 1].map(|i| now.offset[i] - was.offset[i])
}

fn area([left, top, right, bottom]: [i32; 4]) -> i64 {
    i64::from((right - left).max(0)) * i64::from((bottom - top).max(0))
}

fn within<T: PartialOrd + Copy>(a: [T; 4], b: [T; 4]) -> [T; 4] {
    std::array::from_fn(|i| match (i < 2, a[i] > b[i]) {
        (true, true) | (false, false) => a[i],
        _ => b[i],
    })
}

/// What of `a` is not in `b`, as boxes that can be in one another.
fn beside(a: [f32; 4], b: [f32; 4]) -> impl Iterator<Item = [f32; 4]> {
    // What a sum rounds away is no box.
    const LEAST: f32 = 1. / 16.;
    let sides = (0..4).map(move |i| {
        let mut side = a;
        let opposite = (i + 2) % 4;
        side[opposite] = match i < 2 {
            true => a[opposite].min(b[i]),
            false => a[opposite].max(b[i]),
        };
        side
    });
    sides.filter(|side| side[2] - side[0] > LEAST && side[3] - side[1] > LEAST)
}

/// The box of a frame that shows the same as `by` away in the frame before, as far as is known.
#[derive(Clone, Copy)]
struct Same {
    screen: [f32; 2],
    by: [f32; 2],
    left: [i32; 4],
}

impl Same {
    fn new(size: Size, by: [f32; 2]) -> Self {
        let all = screen(size);
        let moved = std::array::from_fn(|i| all[i] + by[i % 2] as i32);
        Self {
            screen: sides(size),
            by,
            left: within(all, moved),
        }
    }

    /// A place of the frame before, where it would be in this one.
    fn moved(&self, edges: [f32; 4]) -> [f32; 4] {
        std::array::from_fn(|i| edges[i] + self.by[i % 2])
    }

    /// The most of it that is beside a box.
    fn without(&self, edges: [f32; 4]) -> [i32; 4] {
        let cut: [i32; 4] = std::array::from_fn(|i| match i < 2 {
            true => edges[i].floor() as i32,
            false => edges[i].ceil() as i32,
        });
        if area(within(cut, self.left)) == 0 {
            return self.left;
        }
        let sides = (0..4).map(|i| {
            let mut side = self.left;
            let opposite = (i + 2) % 4;
            side[opposite] = cut[i];
            side
        });
        sides.max_by_key(|side| area(*side)).unwrap_or_default()
    }

    fn leave(&mut self, edges: [f32; 4]) {
        self.left = self.without(edges);
    }

    fn leave_was(&mut self, was: &Stand) {
        for (_, shown, _) in &was.shown {
            self.leave(self.moved(*shown));
        }
    }

    /// One colour is the same everywhere in a box, wherever that was before. So this is the most that is
    /// in both places, or in neither.
    fn plain(&mut self, now: [f32; 4], was: [f32; 4]) {
        let both = within(now, self.moved(was));
        let inside = std::array::from_fn(|i| match i < 2 {
            true => both[i].ceil() as i32,
            false => both[i].floor() as i32,
        });
        let inside = within(inside, self.left);
        self.leave(now);
        self.leave(self.moved(was));
        if area(inside) > area(self.left) {
            self.left = inside;
        }
    }

    fn page(&mut self, &Stood { page, now, was }: &Stood) {
        let Some(was) = was else {
            now.shown
                .iter()
                .for_each(|(_, shown, _)| self.leave(*shown));
            return;
        };
        if was.drawing != now.drawing {
            now.shown
                .iter()
                .for_each(|(_, shown, _)| self.leave(*shown));
            return self.leave_was(was);
        }
        let renderer = &page.renderer;
        let mut clipped = vec![false; renderer.groups.len()];
        let (mut a, mut b) = (now.shown.iter().peekable(), was.shown.iter().peekable());
        while area(self.left) > 0 {
            let first = [a.peek(), b.peek()]
                .into_iter()
                .flatten()
                .map(|it| it.0)
                .min();
            let Some(at) = first else { return };
            let a = a
                .next_if(|it| it.0 == at)
                .map(|(_, shown, has)| (*shown, *has));
            let b = b
                .next_if(|it| it.0 == at)
                .map(|(_, shown, has)| (*shown, *has));
            let chunk = &renderer.chunks[at];
            let (is, before) = (&now.placed[chunk.group], &was.placed[chunk.group]);
            let by = by(is, before);
            let changed = a.zip(b).is_some_and(|((_, a), (_, b))| a != b);
            if by == self.by && !changed {
                if !std::mem::replace(&mut clipped[chunk.group], true) {
                    self.clips(renderer, now, was, chunk.group);
                }
            } else if (by, is.clip) == ([0.; 2], before.clip) && !changed && chunk.fade.is_none() {
                self.stands(renderer, chunk.instances.clone(), is);
            } else {
                a.into_iter().for_each(|(shown, _)| self.leave(shown));
                b.into_iter()
                    .for_each(|(shown, _)| self.leave(self.moved(shown)));
            }
        }
    }

    /// What moves is the same where its clips show it in both frames.
    fn clips(&mut self, renderer: &Renderer, now: &Stand, was: &Stand, group: usize) {
        let clip = now.placed[group].clip;
        let before = self.moved(was.placed[group].clip);
        beside(clip, before).for_each(|side| self.leave(side));
        beside(before, clip).for_each(|side| self.leave(side));
        let mut round = now.placed[group].round;
        while round != 0 {
            let edges = now.placed[round].edges;
            let before = self.moved(was.placed[round].edges);
            if (0..4).any(|i| (edges[i] - before[i]).abs() > 1. / 16.) {
                self.corners(&renderer.groups[round], edges);
                self.corners(&renderer.groups[round], before);
            }
            round = now.placed[round].next;
        }
    }

    fn corners(&mut self, group: &Group, [left, top, right, bottom]: [f32; 4]) {
        let Corners { x, y } = group.corners.reaches();
        for corner in [
            [left, top, left + x[0], top + y[0]],
            [right - x[1], top, right, top + y[1]],
            [right - x[2], bottom - y[2], right, bottom],
            [left, bottom - y[3], left + x[3], bottom],
        ] {
            if corner[0] < corner[2] && corner[1] < corner[3] {
                self.leave(corner);
            }
        }
    }

    /// Something stands still while the rest moves.
    fn stands(&mut self, renderer: &Renderer, instances: std::ops::Range<u32>, placed: &Placed) {
        for at in instances {
            let edges = renderer.marks[at as usize].edges;
            let edges = std::array::from_fn(|i| edges[i] + placed.offset[i % 2]);
            let [width, height] = self.screen;
            let shown = within(within(edges, placed.clip), [0., 0., width, height]);
            if shown[0] >= shown[2] || shown[1] >= shown[3] {
                continue;
            }
            let covers = &renderer.covers;
            let plain = covers.binary_search_by_key(&(at + 1), |cover| cover.end);
            if placed.round == 0 && plain.is_ok() {
                self.plain(shown, shown);
            } else {
                self.leave(shown);
                self.leave(self.moved(shown));
            }
        }
    }
}
