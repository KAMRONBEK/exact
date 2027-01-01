//! The pictures of a renderer: their textures, and the pixels that go into them.
use super::*;
use crate::picture::is_opaque;
use std::cmp::Reverse;

/// A picture that the renderer has.
pub(super) struct Kept {
    /// Its texture, view and bind group share one handle.
    pub(super) texture: u32,
    /// Whether the texture is in memory of the host's.
    lent: bool,
    /// The pixels to write into it, and how many rows were written, until all are.
    new: Option<New>,
    /// At which call of [`Renderer::forget`] it was needed last.
    needed: u64,
    /// Whether nothing under it shows.
    pub(super) opaque: bool,
}

impl Kept {
    /// Whether a frame has made its texture.
    pub(super) fn is_made(&self) -> bool {
        !matches!(self.new, Some(New::Bytes(_, 0) | New::Lent))
    }
}

/// The pixels of a picture that has no texture yet, or not all of one.
enum New {
    /// To be written, and how many rows were.
    Bytes(Bytes, u32),
    /// To be written into the texture that it has.
    Again(Bytes),
    /// In memory that the host gives the texture.
    Lent,
}

impl Renderer {
    /// The pixels of a picture, as [`RasterKey::resample`] makes them.
    ///
    /// # Panics
    /// When they are not as many as the key says.
    pub fn give(&mut self, key: RasterKey, pixels: Bytes) {
        assert_eq!(
            pixels.len() as u64,
            key.pixels() as u64 * key.depth() as u64
        );
        let opaque = !key.is_mask() && (pixels.opaque || is_opaque(pixels.as_chunks::<4>().0));
        self.add_picture(key, New::Bytes(pixels, 0), opaque);
    }

    /// Takes a picture whose pixels are in memory of the host's. Gives the handle of the texture that
    /// the next frame makes, and the host gives that texture the memory. None if the picture is here.
    pub fn lend(&mut self, key: RasterKey, opaque: bool) -> Option<u32> {
        self.add_picture(key, New::Lent, opaque)
    }

    fn add_picture(&mut self, key: RasterKey, new: New, opaque: bool) -> Option<u32> {
        if self.pictures.contains_key(&key) {
            return None;
        }
        let texture = self.next_texture;
        self.next_texture += 1;
        let kept = Kept {
            texture,
            lent: matches!(new, New::Lent),
            new: Some(new),
            needed: self.forgets,
            opaque,
        };
        self.pictures.insert(key, kept);
        Some(texture)
    }

    /// Gives a picture that it has other pixels, for the whole frames from the next one on. A tile that shows
    /// the picture is not drawn again for that.
    pub fn repaint(&mut self, key: &RasterKey, pixels: Bytes) {
        let Some(kept) = self.pictures.get_mut(key).filter(|kept| !kept.lent) else {
            return;
        };
        kept.new = Some(match kept.is_made() {
            true => New::Again(pixels),
            false => New::Bytes(pixels, 0),
        });
        self.drawing = DRAWINGS.fetch_add(1, Ordering::Relaxed);
    }

    /// The textures in memory of the host's that the frames so far ended.
    pub fn returned(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.returned)
    }

    /// Lets go of the pictures that are not in `keep`, but for as many of the last ones that were as
    /// have `spare` pixels.
    pub(crate) fn forget(&mut self, frame: &mut Frame, keep: &QuickSet<RasterKey>, spare: i64) {
        self.forgets += 1;
        if self.held() <= spare {
            for key in keep {
                if let Some(kept) = self.pictures.get_mut(key) {
                    kept.needed = self.forgets;
                }
            }
            return;
        }
        let mut others = vec![];
        for (key, kept) in &mut self.pictures {
            match keep.contains(key) {
                true => kept.needed = self.forgets,
                // The host gave its texture memory, which that takes when the next frame makes it.
                false if matches!(kept.new, Some(New::Lent)) => {}
                false => others.push((Reverse(kept.needed), kept.texture, *key)),
            }
        }
        others.sort_unstable_by_key(|(needed, texture, _)| (*needed, *texture));
        let mut room = spare;
        for (.., key) in others {
            room -= key.pixels();
            if room < 0
                && let Some(kept) = self.pictures.remove(&key)
            {
                if kept.lent {
                    self.returned.push(kept.texture);
                }
                if !matches!(kept.new, Some(New::Bytes(_, 0))) {
                    destroy(frame, kept.texture);
                }
            }
        }
    }

    /// Lets go of what it has of a picture that no page shows again, in every size.
    pub(crate) fn end_picture(&mut self, number: u32, frame: &mut Frame) {
        let ended = self
            .pictures
            .extract_if(|key, kept| key.picture == number && !matches!(kept.new, Some(New::Lent)));
        for (_, kept) in ended {
            if kept.lent {
                self.returned.push(kept.texture);
            }
            if !matches!(kept.new, Some(New::Bytes(_, 0))) {
                destroy(frame, kept.texture);
            }
        }
    }

    /// Whether it has every picture of the page, and [`Self::forget`] lets go of none.
    pub(crate) fn has_all(&self, spare: i64) -> bool {
        let mut pictures = self.chunks.iter().filter_map(Chunk::picture);
        self.held() <= spare && pictures.all(|key| self.has(&key))
    }

    /// How many pixels its pictures have.
    pub(crate) fn held(&self) -> i64 {
        self.pictures.keys().map(RasterKey::pixels).sum()
    }

    /// Whether it has a picture, or makes it itself.
    pub(crate) fn has(&self, key: &RasterKey) -> bool {
        self.pictures.contains_key(key) || self.washes.contains_key(key)
    }

    /// Makes a picture that is a [`Wash`], unless it is here.
    pub(crate) fn make_wash(&mut self, key: &RasterKey) {
        if !self.pictures.contains_key(key)
            && let Some(wash) = self.washes.get(key)
        {
            let pixels = wash.pixels();
            self.give(*key, pixels);
        }
    }

    /// Makes those that show on a screen.
    pub(crate) fn make_shown(&mut self, screen: [f32; 2], placed: &[Placed]) {
        if self.washes.is_empty() {
            return;
        }
        let shown = self.chunks.iter();
        let shown = shown.filter(|chunk| chunk.shown(screen, placed).is_some());
        let keys: Vec<_> = shown.filter_map(Chunk::picture).collect();
        for key in &keys {
            self.make_wash(key);
        }
    }

    /// A frame that writes a part of the pictures given since the last frame, or none when all are
    /// written. A host submits these before a frame that draws, so that none is as large as all the
    /// pictures of a page.
    pub fn feed(&mut self) -> Option<Frame> {
        let written = |kept: &Kept| !matches!(kept.new, Some(New::Bytes(..)));
        if self.pictures.values().all(written) {
            return None;
        }
        let mut frame = self.memory();
        if !self.ready {
            self.create(&mut frame);
            self.ready = true;
        }
        self.write(&mut frame, PART);
        Some(frame)
    }

    /// Writes the pictures given since the last frame.
    pub(crate) fn upload(&mut self, frame: &mut Frame) {
        self.write(frame, usize::MAX);
    }

    /// Writes at most so many bytes of them, or one row.
    fn write(&mut self, frame: &mut Frame, most: usize) {
        let new = self.pictures.iter().filter(|(_, kept)| kept.new.is_some());
        let mut new: Vec<_> = new.map(|(key, kept)| (kept.texture, *key)).collect();
        new.sort_unstable_by_key(|(index, _)| *index);
        let written = |key: &RasterKey| !self.pictures[key].lent;
        let bytes: usize = new
            .iter()
            .filter(|(_, key)| written(key))
            .map(|(_, key)| key.pixels() as usize * key.depth())
            .sum();
        // What the rest of the frame writes fits too, so that the pictures are not copied again.
        let room = frame.bytes.len() + bytes.min(most) + REST;
        if frame.bytes.capacity() < room {
            // Memory that grows is copied with all that it has room for.
            let mut larger = Vec::with_capacity(room);
            larger.extend_from_slice(&frame.bytes);
            frame.bytes = larger;
        }
        let end = most.saturating_add(frame.bytes.len());
        for (index, key) in new {
            let kept = self.pictures.get_mut(&key).expect("a new picture");
            let (pixels, from) = match kept.new.take() {
                Some(New::Bytes(pixels, from)) => (pixels, from),
                Some(New::Again(pixels)) => {
                    let [width, height] = key.size;
                    let (x, y) = (0, 0);
                    let region = Rect {
                        x,
                        y,
                        width,
                        height,
                    };
                    let row = width * key.depth() as u32;
                    let bytes = append(frame, &pixels);
                    let texture = Handle::new(index, 1);
                    frame
                        .commands
                        .push(Command::WriteTexture(texture, region, bytes, row, 0));
                    continue;
                }
                Some(New::Lent) => {
                    let read = TextureUsage::TEXTURE_BINDING;
                    self.create_texture(frame, index, key.size, Format::Rgba8Unorm, read, None);
                    continue;
                }
                None => continue,
            };
            let [width, height] = key.size;
            let row = width as usize * key.depth();
            let format = match key.is_mask() {
                true => Format::R8Unorm,
                false => Format::Rgba8Unorm,
            };
            let room = end.saturating_sub(frame.bytes.len()) / row;
            let rows = room.max(usize::from(frame.bytes.is_empty()));
            let to = height.min(from.saturating_add(rows.try_into().unwrap_or(height)));
            let bytes = append(frame, &pixels[from as usize * row..to as usize * row]);
            if to < height {
                kept.new = Some(New::Bytes(pixels, to));
            }
            if from < to {
                let region = Rect {
                    x: 0,
                    y: from,
                    width,
                    height: to - from,
                };
                let texture = Handle::new(index, 1);
                let write = Command::WriteTexture(texture, region, bytes, row as u32, 0);
                if from == 0 {
                    self.create_texture(frame, index, key.size, format, WRITTEN, Some(write));
                } else {
                    frame.commands.push(write);
                }
            }
            if to < height {
                return;
            }
        }
    }
}
