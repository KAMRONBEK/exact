//! CSS `filter` on a box (Filter Effects 1 §12; LLP 1055.000 §0): the box
//! and what it holds painted as they would show unfiltered, into a picture
//! of their own, the kernel's chain run over it, and the result placed
//! where they would have painted, so the box's clip, mask and opacity apply
//! after the filter, as CSS orders them. An SVG element's filter is its
//! `svg`'s (`island.rs`).
//!
//! The walk is the same walk with its backend swapped, so boxes, fields and
//! hits are recorded exactly as without a filter. An upright box drawn in the
//! frame's pixels runs the chain in device pixels; a turned, reflected or
//! skewed box, or one inside such a box's filter picture, pictures and filters
//! in box coordinates before `ts` places the filtered island, so
//! `drop-shadow()` offsets and anisotropic blur follow the box's axes and a
//! nested picture covers what its ancestor's picture reads.
use super::*;

/// A frame larger than this on a side is not pictured: the box paints
/// unfiltered, as before.
const MAX_SIDE: u32 = 8192;

impl Painter {
    /// A node's content, through its `filter` when it has a chain and the
    /// backend places a picture (a fully transparent box's walk does not).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn box_content(
        &mut self,
        walk: &mut Walk<'_, '_>,
        node: &NodeRef<'_>,
        rect: Rect4,
        ts: Transform,
        offset: PaintOffset,
        clip_rect: Option<Rect4>,
        p: &Presented,
    ) {
        // A running transition's list over the row (LLP 1003.002 D8).
        let moving = walk
            .take_sampled_filter(node.id)
            .unwrap_or_else(|| (walk.scene.filters)(node.id))
            .map(|f| exact_kernel::motion::filter_list(&f, node.text_color()));
        let list = moving.as_ref().unwrap_or(&node.style.filter);
        let chain = (self.backend.supports_island_image() && !list.is_none())
            .then(|| exact_kernel::svg::scene::box_filter(list, node.style.text_color, self.dark))
            .flatten()
            .filter(|chain| !chain.primitives.is_empty());
        let (width, height) = self.viewport;
        let (pw, ph) = (
            (width * self.scale).ceil() as u32,
            (height * self.scale).ceil() as u32,
        );
        let Some(chain) = chain.filter(|_| pw > 0 && ph > 0 && pw <= MAX_SIDE && ph <= MAX_SIDE)
        else {
            self.content(walk, node, rect, ts, offset, clip_rect, p);
            return;
        };
        // What the chain reads and writes: the box and what it paints past
        // itself, grown by how far the chain spreads (its region over a box
        // of no size), in the box's space.
        let (x, y, w, h) = rect;
        let cap = (2.0 * w.max(h).max(64.0)).max(width.max(height));
        let ((left, top, right, bottom), _) = space::reach(self, walk, node, rect, ts, offset, cap);
        let (rx, ry, rw, rh) = chain.region;
        let region = (
            x - left + rx,
            y - top + ry,
            left + w + right + rw,
            top + h + bottom + rh,
        );
        // Damage never looks past a box; a row's bounds hold what it paints.
        self.damage.unsupported = true;
        self.row_reach(bbox(ts, region));
        // A backend that filters on the GPU draws the box's ops through the
        // chain, so its row stays kept (LLP 1172.023.001 D1).
        if self.backend.push_filter(&chain.primitives, region, ts) {
            self.content(walk, node, rect, ts, offset, clip_rect, p);
            self.backend.pop_filter();
            return;
        }
        // A picture is not a retained row.
        self.row_refuse();
        if let Some((recorder, inverse)) = self.recording().zip(space::inverse_affine(ts)) {
            let drawing = self.record_layer(|painter| {
                painter.content(walk, node, rect, ts, offset, clip_rect, p);
            });
            let normalized = tape::Recorder::default();
            normalized.nest(Rc::new(drawing), inverse);
            recorder.filter(
                Filter {
                    chain,
                    region,
                    viewport: self.viewport,
                    scale: self.scale,
                },
                Rc::new(normalized.tape()),
                ts,
            );
            return;
        }
        // What the picture reads: the region on the device, in whole pixels,
        // within the window grown by how far the chain reaches (at most four
        // windows of pixels), so the window's pixels read what lies past its
        // edge. A row is walked from its own origin, so there the window
        // stands at the row and the reach holds a filter left of or above
        // it. A region past that is drawn only over the window, which is all
        // of a page it shows.
        let s = self.scale;
        let space = self.pixel_space();
        if !on_device(ts, space.0) {
            let grid = box_filter_grid(region, chain.region, self.viewport, s, ts, space);
            let picture: Box<dyn Backend> = match grid {
                Some((_, cw, ch, to_local, inv)) => {
                    let mut r = crate::raster::Raster::transparent_view(to_local.pre_concat(inv));
                    r.begin(cw as f32 / s, ch as f32 / s, s);
                    Box::new(r)
                }
                None => Box::new(layer::Unpainted::<false>),
            };
            let frame = self.replace_picture_backend(walk.scene.kernel, picture);
            self.content(walk, node, rect, ts, offset, clip_rect, p);
            let painted = self
                .restore_picture_backend(walk.scene.kernel, frame)
                .finish();
            if let (Some((pic, ..)), Ok(pixels)) = (grid, painted) {
                run_box_filter(self.backend.as_mut(), pixels, chain.primitives, pic, ts);
            }
            return;
        }
        let (pw, ph) = (pw as f32, ph as f32);
        let b = bbox(ts, region);
        let (rx, ry, rw, rh) = chain.region;
        let device = ts.sx.hypot(ts.ky).max(ts.kx.hypot(ts.sy)) * s;
        let reach = [-rx, rx + rw, -ry, ry + rh].into_iter().fold(0.0, f32::max) * device;
        // (pw + 2r)(ph + 2r) = 4 pw ph.
        let most = (((pw + ph).powi(2) + 12.0 * pw * ph).sqrt() - (pw + ph)) / 4.0;
        let r = reach.min(most).ceil();
        let whole = (
            (b.0 * s).floor(),
            (b.1 * s).floor(),
            ((b.0 + b.2) * s).ceil(),
            ((b.1 + b.3) * s).ceil(),
        );
        let (x0, y0, x1, y1) = (
            whole.0.max(-r),
            whole.1.max(-r),
            whole.2.min(pw + r),
            whole.3.min(ph + r),
        );
        let shown = match (x0, y0, x1, y1) == whole {
            true => whole,
            false => (x0.max(0.0), y0.max(0.0), x1.min(pw), y1.min(ph)),
        };
        let (cw, ch) = ((x1 - x0).max(0.0), (y1 - y0).max(0.0));
        let mut picture: Box<dyn Backend> =
            Box::new(crate::raster::Raster::transparent_at((x0, y0)));
        picture.begin(cw / s, ch / s, s);
        let frame = self.replace_picture_backend(walk.scene.kernel, picture);
        self.content(walk, node, rect, ts, offset, clip_rect, p);
        let painted = self
            .restore_picture_backend(walk.scene.kernel, frame)
            .finish();
        let Ok(mut pixels) = painted else {
            return;
        };
        let k = (ts.sx * ts.sy).sqrt();
        if !(k.is_finite() && k > 0.0 && shown.2 > shown.0 && shown.3 > shown.1) {
            return;
        }
        let (cw, ch) = (pixels.width(), pixels.height());
        let filter = exact_kernel::svg::filter::Filter {
            region,
            primitives: chain.primitives,
        };
        let space = exact_svg_raster::filter::Space {
            origin: ((x0 / s - ts.tx) / ts.sx, (y0 / s - ts.ty) / ts.sy),
            scale: (ts.sx * s, ts.sy * s),
        };
        exact_svg_raster::filter::run(&filter, pixels.data_mut(), cw as usize, ch as usize, space);
        let (sx0, sy0, sx1, sy1) = shown;
        let pixels = match shown == (x0, y0, x1, y1) {
            true => pixels,
            false => match crop(&pixels, (sx0 - x0, sy0 - y0, sx1 - sx0, sy1 - sy0)) {
                Some(window) => window,
                None => return,
            },
        };
        let (cw, ch) = (pixels.width(), pixels.height());
        self.backend.island_image(
            Arc::new(pixels),
            (sx0 / s, sy0 / s, cw as f32 / s, ch as f32 / s),
            Transform::identity(),
            0,
        );
    }
}

/// `(x, y, w, h)` of `pixels`, in whole pixels; `None` when it holds none.
fn crop(pixels: &Pixmap, (x, y, w, h): Rect4) -> Option<Pixmap> {
    let (x, y) = (x as usize, y as usize);
    let mut out = Pixmap::new(w as u32, h as u32)?;
    let (from, row) = (pixels.width() as usize * 4, w as usize * 4);
    for (line, dst) in out.data_mut().chunks_exact_mut(row).enumerate() {
        let at = (y + line) * from + x * 4;
        dst.copy_from_slice(&pixels.data()[at..at + row]);
    }
    Some(out)
}

/// The filter belongs to removed paint; its source commands remain replayable.
pub(super) struct Filter {
    chain: exact_kernel::svg::filter::Filter,
    region: Rect4,
    viewport: (f32, f32),
    scale: f32,
}

impl Filter {
    pub(super) fn region(&self, drawing: &tape::Tape, live: tape::Live<'_, '_>) -> Rect4 {
        let bounds = drawing.bounds(live, Transform::identity()).map(|r| {
            let (x, y, w, h) = self.chain.region;
            (r.0 + x, r.1 + y, r.2 + w, r.3 + h)
        });
        bounds.map_or(self.region, |r| rows::union(Some(self.region), r))
    }

    pub(super) fn replay(
        &self,
        backend: &mut dyn Backend,
        text: &mut TextEngine,
        drawing: &tape::Tape,
        ts: Transform,
        live: Option<tape::Live<'_, '_>>,
    ) {
        let (viewport, scale) = live.map_or((self.viewport, self.scale), |l| (l.viewport, l.scale));
        let region = live.map_or(self.region, |l| self.region(drawing, l));
        let space = super::placed::pixel_space(backend, viewport, scale);
        if !on_device(ts, space.0) {
            let Some((pic, cw, ch, to_local, inv)) =
                box_filter_grid(region, self.chain.region, viewport, scale, ts, space)
            else {
                return;
            };
            let mut raster = crate::raster::Raster::transparent_view(to_local.pre_concat(inv));
            raster.begin(cw as f32 / scale, ch as f32 / scale, scale);
            drawing.replay_live(&mut raster, text, ts, live);
            if let Ok(pixels) = raster.finish() {
                run_box_filter(backend, pixels, self.chain.primitives.clone(), pic, ts);
            }
            return;
        }
        let mut raster = crate::raster::Raster::transparent();
        raster.begin(viewport.0, viewport.1, scale);
        drawing.replay_live(&mut raster, text, ts, live);
        if let Ok(source) = raster.finish() {
            filtered(backend, source, self.chain.clone(), region, ts, scale);
        }
    }
}

/// Whether a box's filter runs in device pixels: the box `ts` places keeps
/// the device's axes and their directions, and its backing is the frame's
/// pixels, offset at most. Any other is pictured in the box's space, bounded
/// by what its backing shows.
fn on_device(ts: Transform, to_backing: Transform) -> bool {
    let t = to_backing;
    ts.kx == 0.0
        && ts.ky == 0.0
        && ts.sx > 0.0
        && ts.sy > 0.0
        && t.kx == 0.0
        && t.ky == 0.0
        && t.sx == 1.0
        && t.sy == 1.0
}

/// A filter's picture in its box's space: the part of `region` the chain reads
/// for what the backing `space` shows, which is the window or a filtered
/// ancestor's picture. Its rectangle in the box's space, its size in pixels,
/// the map from that space to its points, and `ts`'s inverse.
fn box_filter_grid(
    region: Rect4,
    spread: Rect4,
    viewport: (f32, f32),
    scale: f32,
    ts: Transform,
    (to_backing, (bw, bh)): crate::placement::PixelSpace,
) -> Option<(Rect4, u32, u32, Transform, Transform)> {
    let inv = space::inverse_affine(ts)?;
    let shown = space::inverse_affine(to_backing.pre_concat(ts))?;
    let vis = bbox(shown, (0.0, 0.0, bw as f32 / scale, bh as f32 / scale));
    let (rx, ry, rw, rh) = spread;
    let (pad_x, pad_y) = ((-rx).max(rx + rw).max(0.0), (-ry).max(ry + rh).max(0.0));
    let pic = intersect(
        region,
        (
            vis.0 - pad_x,
            vis.1 - pad_y,
            vis.2 + 2.0 * pad_x,
            vis.3 + 2.0 * pad_y,
        ),
    );
    if !(pic.2 > 0.0 && pic.3 > 0.0 && [pic.0, pic.1, pic.2, pic.3].into_iter().all(f32::is_finite))
    {
        return None;
    }
    let (mut sx, mut sy) = (ts.sx.hypot(ts.ky) * scale, ts.kx.hypot(ts.sy) * scale);
    if !(sx.is_finite() && sy.is_finite() && sx > 0.0 && sy > 0.0) {
        return None;
    }
    let max_side = MAX_SIDE as f32;
    let max_area = (4.0 * (viewport.0 * scale).ceil() * (viewport.1 * scale).ceil()).max(65536.0);
    let (pw_l, ph_l) = (pic.2 * sx, pic.3 * sy);
    let fit = (max_side / pw_l)
        .min(max_side / ph_l)
        .min((max_area / (pw_l * ph_l)).sqrt())
        .min(1.0);
    if !(fit.is_finite() && fit > 0.0) {
        return None;
    }
    sx *= fit;
    sy *= fit;
    let cw = (pic.2 * sx).ceil().clamp(1.0, max_side) as u32;
    let ch = (pic.3 * sy).ceil().clamp(1.0, max_side) as u32;
    let (sx, sy) = (cw as f32 / pic.2, ch as f32 / pic.3);
    let to_local = Transform::from_scale(sx / scale, sy / scale).pre_translate(-pic.0, -pic.1);
    Some((pic, cw, ch, to_local, inv))
}

fn run_box_filter(
    backend: &mut dyn Backend,
    mut pixels: Pixmap,
    primitives: Vec<exact_kernel::svg::filter::Primitive>,
    pic: Rect4,
    ts: Transform,
) {
    let (pw, ph) = (pixels.width(), pixels.height());
    let filter = exact_kernel::svg::filter::Filter {
        region: pic,
        primitives,
    };
    let space = exact_svg_raster::filter::Space {
        origin: (pic.0, pic.1),
        scale: (pw as f32 / pic.2, ph as f32 / pic.3),
    };
    exact_svg_raster::filter::run(&filter, pixels.data_mut(), pw as usize, ph as usize, space);
    backend.island_image(Arc::new(pixels), pic, ts, 0);
}

fn filtered(
    backend: &mut dyn Backend,
    source: Pixmap,
    chain: exact_kernel::svg::filter::Filter,
    region: Rect4,
    ts: Transform,
    scale: f32,
) {
    let k = (ts.sx * ts.sy).sqrt();
    if !(k.is_finite() && k > 0.0) {
        return;
    }
    // Its bounds on the device, whole pixels, within the frame.
    let s = scale;
    let b = bbox(ts, region);
    let x0 = (b.0 * s).floor().max(0.0);
    let y0 = (b.1 * s).floor().max(0.0);
    let x1 = ((b.0 + b.2) * s).ceil().min(source.width() as f32);
    let y1 = ((b.1 + b.3) * s).ceil().min(source.height() as f32);
    if !(x1 > x0 && y1 > y0) {
        return;
    }
    let (cw, ch) = ((x1 - x0) as u32, (y1 - y0) as u32);
    let Some(mut pixels) = Pixmap::new(cw, ch) else {
        return;
    };
    let stride = source.width() as usize * 4;
    let row = cw as usize * 4;
    for (line, out) in pixels.data_mut().chunks_exact_mut(row).enumerate() {
        let at = (y0 as usize + line) * stride + x0 as usize * 4;
        out.copy_from_slice(&source.data()[at..at + row]);
    }
    let filter = exact_kernel::svg::filter::Filter {
        region,
        primitives: chain.primitives,
    };
    let space = exact_svg_raster::filter::Space {
        origin: ((x0 / s - ts.tx) / ts.sx, (y0 / s - ts.ty) / ts.sy),
        scale: (ts.sx * s, ts.sy * s),
    };
    exact_svg_raster::filter::run(&filter, pixels.data_mut(), cw as usize, ch as usize, space);
    backend.island_image(
        Arc::new(pixels),
        (x0 / s, y0 / s, cw as f32 / s, ch as f32 / s),
        Transform::identity(),
        0,
    );
}
