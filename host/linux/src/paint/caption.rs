//! A line of text in the bitmap font, as quads where the painter collects them.
use super::*;

pub(super) fn caption<const HARDWARE: bool>(
    frame: &mut Frame,
    batch: &mut Option<&mut Vec<Quad>>,
    line: &str,
    (x, y): (i32, i32),
    scale: u32,
    clip: Clip,
    rgba: u32,
) {
    if let Some(quads) = batch.as_mut().filter(|_| HARDWARE) {
        let start = quads.len();
        if clip.round.is_none()
            && rgba & 255 == 255
            && scale <= MAX_EDGE as u32 / font::LINE.max(u16::BITS)
        {
            let (w, h) = (u16::BITS * scale, font::LINE * scale);
            let mut cell = Rect::new(x, y, w as i32, h as i32);
            if clip.rect.is_empty() || y >= clip.rect.y + clip.rect.h || y + cell.h <= clip.rect.y {
                return;
            }
            for ch in line.chars().filter(|&ch| !font::invisible(ch)) {
                if cell.x >= clip.rect.x + clip.rect.w {
                    break;
                }
                let index = font::glyph_index(ch);
                let seen = cell.intersect(clip.rect);
                if !seen.is_empty() && ch != ' ' {
                    if quads.len() >= MAX_QUADS || index > u8::MAX as usize {
                        // Replay earlier lines exactly once, then paint this whole line.
                        quads.truncate(start);
                        flush::<HARDWARE>(frame, batch);
                        return frame.text(line, x, y, scale, clip, rgba);
                    }
                    quads.push(Quad {
                        rect: cell,
                        clip: seen,
                        rgba,
                        radius: 0,
                        glyph: Some(index as u8),
                    });
                }
                cell.x += i32::from(font::GLYPHS[index].0) * scale as i32;
            }
            return;
        }
        flush::<HARDWARE>(frame, batch);
    }
    frame.text(line, x, y, scale, clip, rgba);
}
