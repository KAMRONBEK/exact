use super::*;

impl Session {
    pub(super) fn encode_text_style(
        &self,
        mut buf: &mut Vec<u8>,
        id: u32,
        n: &exact_scene::Node,
        dark: bool,
        host_dark: bool,
        shade: impl Fn(u32, u32) -> u32,
    ) {
        #[cfg(not(exact_dynamic_colours))]
        let _ = host_dark;
        #[cfg(exact_canvas_images)]
        let (is_symbol, is_raster_image) = if n.kind == Kind::Image as u32 {
            let sym = self
                .snapshot
                .row::<ImageSource>(id)
                .is_some_and(|(src, _)| src.kind == 2);
            (sym, !sym)
        } else {
            (false, false)
        };
        #[cfg(not(exact_canvas_images))]
        let (_is_symbol, is_raster_image) = (false, false);
        #[cfg(all(not(exact_canvas_images), exact_dynamic_colours))]
        let is_symbol = _is_symbol;
        let mut text_color_opt = if !is_raster_image {
            self.snapshot
                .row::<TextColour>(id)
                .map(|(c, _)| rgba_to_argb(shade(c.light, c.dark)))
        } else {
            None
        };
        let heading = self.snapshot.row::<Heading>(id).map(|(h, _)| h);
        let font = self.snapshot.row::<Font>(id).map(|(f, _)| f.size);
        let font_size = font.or_else(|| heading.map(|h| h.size)).unwrap_or_default();
        let mut font_weight = heading.map_or(400, |h| h.weight as u16);
        let mut text_align = 0u8;
        #[allow(unused_mut)]
        let mut text_flags = 0u8;
        #[allow(unused_mut)]
        let (mut opacity, mut styled) = (1.0f32, false);
        #[allow(unused_mut)]
        let (mut line_height, mut font_family, mut spacing, mut max_lines) = (0., 0, 0., 0);
        #[cfg(exact_canvas_images)]
        let object_fit = self.snapshot.row::<ImageStyle>(id).map_or(0u8, |(s, _)| {
            if s.tint != 0 {
                text_color_opt = Some(rgba_to_argb(shade(s.light, s.dark)));
            }
            s.fit.saturating_sub(1) as u8
        });
        #[cfg(exact_dynamic_colours)]
        dynamic_colours::apply_text_roles(
            &self.snapshot,
            id,
            dark,
            host_dark,
            self.dynamic_colours.palette.as_ref(),
            is_symbol,
            &mut text_color_opt,
        );
        #[cfg(exact_dynamic_colours)]
        let caption = (is_symbol || n.kind == Kind::Text as u32)
            && self
                .snapshot
                .parent(id)
                .and_then(|pid| self.snapshot.item(pid))
                .is_some_and(|item| item.node.kind == Kind::Button as u32);
        #[cfg(not(exact_dynamic_colours))]
        let caption = false;
        #[cfg(exact_canvas_images)]
        if !caption && text_color_opt.is_none() && is_symbol {
            text_color_opt = Some(self.default_ink_argb(dark));
        }
        #[cfg(not(exact_canvas_images))]
        let object_fit = 0u8;

        if let Some((ts, _)) = self.snapshot.row::<TextStyle>(id) {
            if ts.weight != 0 {
                font_weight = ts.weight as u16;
            }
            // Left is an edge of the box. Without an alignment, a paragraph's own direction decides.
            text_align = match ts.alignment {
                1 if !cfg!(exact_text_root) => 3,
                2 => 1,
                3 | 6 => 2,
                _ => 0,
            };
            #[cfg(exact_typography)]
            {
                if ts.overflow == crate::measure::CUTS_MIDDLE {
                    text_align |= 0x40;
                }
                if ts.line_height_set != 0 {
                    line_height = ts.line_height;
                }
                text_flags = (ts.numeric & 1) as u8 | (u8::from(ts.slant != 0) << 1);
                if cfg!(exact_text_decoration) {
                    text_flags |= ((ts.decoration & 3) as u8) << 2;
                }
                max_lines = crate::measure::line_limit(ts.whitespace, ts.clamp);
                // Bit 7 without bit 6 announces the limit of a text that wraps, after font_family.
                text_flags |= match max_lines {
                    0 => 0,
                    1 if crate::measure::wraps_into_one_line(
                        ts.whitespace,
                        ts.clamp,
                        ts.overflow,
                    ) =>
                    {
                        0x80
                    }
                    1 if ts.clamp != 1 && ts.overflow == 0 => 0x40,
                    1 => 0xc0,
                    _ => 0x80,
                };
                spacing = ts.spacing;
                font_family = ts.family.min(u32::from(u16::MAX)) as u16;
            }
        }
        #[cfg(exact_native)]
        if let Some((ef, _)) = self.snapshot.row::<Effect>(id) {
            opacity = ef.opacity;
            styled = ef.disabled_styled != 0;
            if ef.interactive == 0 {
                text_flags |= 1 << 5;
            }
        }
        let opacity = n.drawn_opacity(opacity, styled);
        if !caption
            && text_color_opt.is_none()
            && (n.kind == Kind::Text as u32
                || crate::fields::field_surface(n.kind)
                || cfg!(exact_dynamic_colours) && n.kind == Kind::Button as u32)
        {
            text_color_opt = Some(match n.kind == Kind::Text as u32 {
                true => self.default_ink_argb(dark),
                false => self.default_on_surface_argb(dark),
            });
        }
        let has_text_color = u8::from(text_color_opt.is_some());

        let language = sparse::text_language(&self.snapshot, id);
        if !language.is_empty() {
            text_align |= 0x20;
        }
        let line_inks = sparse::line_inks(&self.snapshot, id, dark, &mut text_flags);
        if let Some((.., start)) = line_inks {
            text_align |= 0x10 | if start & 96 != 0 { 12 } else { start };
        }
        push_u32(&mut buf, text_color_opt.unwrap_or(0));
        push_f32(&mut buf, font_size);
        push_u16(&mut buf, font_weight);
        push_f32(&mut buf, line_height);
        // The alignment byte also has the place of the ellipsis, and announces an optional
        // spacing after the line limit. Bit 5 announces a language after the spacing, and bit 4
        // the look of the lines after the language. Bit 3 says that the text underlines again what
        // a box around it underlines, and bit 2 that it is out of the flow of such a box.
        // Those two cases exclude each other. Both bits together announce a byte
        // with the starts of both lines after the offset.
        buf.push(text_align | (u8::from(spacing != 0.) << 7));
        // Bits 2 and 3 carry underline and line-through.
        buf.push(text_flags | (has_text_color << 4));
        push_f32(&mut buf, opacity);
        buf.push(object_fit);
        push_u16(&mut buf, font_family);
        if text_flags & 0xc0 == 0x80 {
            push_u32(&mut buf, max_lines);
        }
        if spacing != 0. {
            push_f32(&mut buf, spacing);
        }
        if !language.is_empty() {
            push_str(&mut buf, language);
        }
        if let Some((inks, offset, start)) = line_inks {
            inks.into_iter().for_each(|ink| push_u32(&mut buf, ink));
            push_f32(&mut buf, offset);
            if start & 96 != 0 {
                buf.push(start);
            }
        }
    }
}
