use super::*;

impl PaintOp {
    pub(super) fn new(field: PaintField, value: PaintValue, apply: Apply) -> Self {
        Self {
            field,
            value,
            apply,
        }
    }

    #[cfg(any(not(exact_core_product), exact_text_line_ink, exact_core_dynamic))]
    scalar!(text_stroke_width, TextStrokeWidth, Points, f32::from_bits);
    #[cfg(any(not(exact_core_product), exact_text_line_ink, exact_core_dynamic))]
    pub fn text_stroke_color(pair: Option<[u32; 2]>) -> Self {
        match pair {
            Some(pair) => Self::new(
                PaintField::TextStrokeColor,
                PaintValue::Pair(pair),
                |p, pair, _, _| p.text_stroke_color = Some(pair),
            ),
            None => Self::new(
                PaintField::TextStrokeColor,
                PaintValue::Current,
                |p, _, _, _| p.text_stroke_color = None,
            ),
        }
    }

    scalar!(opacity, Opacity, Opacity, optional_float);
    scalar!(translate_z, TranslateZ, Points, optional_float);
    scalar!(foreground_blur, ForegroundBlur, Points, optional_float);
    scalar!(press_opacity, PressOpacity, Opacity, optional_float);
    scalar!(press_opacity_to, PressOpacityTo, Opacity, optional_float);
    scalar!(press_scale, PressScale, Points, optional_float);
    scalar!(layout_duration, Transition, Points, optional_float);
    scalar!(fit => object_fit, ObjectFit, Fit, identity);
    scalar!(symbol_rendering, SymbolRendering, Fit, identity);
    scalar!(symbol_scale, SymbolScale, Fit, |n| n as u8);
    scalar!(
        symbol_color_rendering_mode,
        SymbolColorRenderingMode,
        Fit,
        |n| n as u8
    );
    scalar!(
        symbol_variable_value_mode,
        SymbolVariableValueMode,
        Fit,
        |n| n as u8
    );
    scalar!(symbol_value, SymbolValue, Fit, identity);
    scalar!(animation_start, AnimationStart, Fit, Some);
    scalar!(symbol_replace, SymbolEffect, Fit, |n| n != 0);
    scalar!(press_haptic, PressHaptic, Fit, identity);
    #[cfg(any(not(exact_core_product), exact_popover_side, exact_core_dynamic))]
    scalar!(popover_side, PositionArea, Fit, identity);
    scalar!(scroll_edge_effect, ScrollEdgeEffect, Fit, |n| n as u16);
    scalar!(scroll_edge_hidden, ScrollEdgeHidden, Fit, |n| n as u8);
    scalar!(cursor, Cursor, Fit, |n| exact_schema::Cursor::from_wire(
        n as u8
    )
    .unwrap_or_default());
    scalar!(color_scheme, ColorScheme, Fit, |n| Some(n as u8));
    #[cfg(any(not(exact_core_product), exact_font_smoothing, exact_core_dynamic))]
    scalar!(font_smoothing, FontSmoothing, Fit, identity);

    pub fn z_index(value: Option<i32>) -> Self {
        Self::new(
            PaintField::ZIndex,
            PaintValue::Index(value),
            |out, [bits, present], _, _| out.z_index = (present != 0).then_some(bits as i32),
        )
    }

    #[cfg(any(not(exact_core_product), exact_vectors))]
    pub fn vector_metric(index: u8, bits: u32) -> Self {
        Self::new(
            PaintField::VectorMetric(index),
            PaintValue::Points(bits),
            |out, [bits, _], [i, _], _| out.vector_metrics[i as usize] = f32::from_bits(bits),
        )
    }

    pair!(background, Background, identity);
    #[cfg(any(not(exact_core_product), exact_platform_paint))]
    pub fn platform_background(key: u16, pair: [u32; 2]) -> Self {
        Self::new(
            PaintField::Background,
            PaintValue::Platform(key, pair),
            |out, pair, [key, _], _| {
                out.background = pair;
                out.platform_background = Some(key as u16);
            },
        )
    }

    pair!(glass_tint, GlassTint, Some);
    pair!(press_background_color, PressBackgroundColor, Some);
    pub fn press_background_role(role: u8, pair: [u32; 2]) -> Self {
        Self::new(
            PaintField::PressBackgroundColor,
            PaintValue::RolePair(role, pair),
            |out, pair, [role, _], _| {
                out.press_background_color = Some(pair);
                out.press_background_role = role as u8;
            },
        )
    }
    pair!(translate, Translate, optional_pair);
    pair!(translate_percent, TranslatePercent, optional_pair);
    pair!(scale, Scale, optional_pair);
    paint_color!(fill, Fill, VectorColor, None);
    paint_color!(stroke, Stroke, VectorColor, None);
    paint_color!(tint, Tint, Tint);

    pub fn border(side: u8, pair: [u32; 2]) -> Self {
        Self::new(
            PaintField::Border(side),
            PaintValue::Pair(pair),
            |o, p, [s, _], _| o.borders[s as usize] = Some(p),
        )
    }
    /// A literal link keeps the pair of a role the platform draws in the accent,
    /// so a host can still follow the tint of the view it paints.
    pub fn accent_background(pair: [u32; 2]) -> Self {
        Self::new(
            PaintField::Background,
            PaintValue::Accent(pair),
            |out, pair, _, _| {
                out.background = pair;
                #[cfg(exact_native)]
                {
                    out.accent |= 1;
                }
            },
        )
    }
    pub fn accent_border(side: u8, pair: [u32; 2]) -> Self {
        Self::new(
            PaintField::Border(side),
            PaintValue::Accent(pair),
            |out, pair, [side, _], _| {
                out.borders[side as usize] = Some(pair);
                #[cfg(exact_native)]
                {
                    out.accent |= 2 << side;
                }
            },
        )
    }
    pub fn border_current(side: u8) -> Self {
        Self::new(
            PaintField::Border(side),
            PaintValue::Current,
            |out, _, [s, _], _| {
                out.borders[s as usize] = None;
                out.roles[s as usize + 1] = 0;
            },
        )
    }
    pub fn role(field: PaintField, role: u8) -> Self {
        Self::new(field, PaintValue::Role(role), |out, d, [s, _], _| {
            out.roles[s as usize] = d[0] as u8
        })
    }
    /// [`Self::role`] with the mark of [`Self::accent_background`] and [`Self::accent_border`].
    pub fn accent_role(field: PaintField, role: u8) -> Self {
        Self::new(field, PaintValue::AccentRole(role), |out, d, [s, _], _| {
            out.roles[s as usize] = d[0] as u8;
            #[cfg(exact_native)]
            {
                out.accent |= 1 << s;
            }
        })
    }
    corner!(points, Points, |out, [n, _], [i, _], _| {
        out.corners[i as usize] = [f32::from_bits(n); 2];
        out.corners_written = true;
    });
    corner!(concentric, Concentric, |out, [n, _], [i, _], _| {
        out.corners[i as usize] = [f32::from_bits(n); 2];
        out.corners_written = true;
        out.concentric.follow(i as u8);
    });
    corner!(em, Em, |out, [n, _], [i, _], basis| {
        let font = basis.row.layout.map_or(16., |l| l.text.size(l.font_size));
        out.corners[i as usize] = [font * f32::from_bits(n); 2];
        out.corners_written = true;
    });
    corner!(percent, Percent, |out, [n, _], [i, _], basis| {
        out.corners[i as usize] = percent_of(basis.size, f32::from_bits(n));
        out.corners_written = true;
    });
    pub fn rem(i: u8, n: f32) -> Option<Self> {
        let valid = n >= 0. && (n * exact_core::style_ir::range::FONT_SIZE_END).is_finite();
        valid.then(|| {
            Self::new(
                PaintField::Corner(i),
                PaintValue::Rem(n.to_bits()),
                |out, [n, _], [i, _], basis| {
                    let limit = basis.row.layout.map_or(0, |l| l.text_limit());
                    let body = basis.core.body_font().limited(limit);
                    out.corners[i as usize] = [body.points() * f32::from_bits(n); 2];
                    out.corners_written = true;
                },
            )
        })
    }
    pub fn clear_rotation() -> Self {
        Self::new(PaintField::Rotate, PaintValue::None, |out, _, _, _| {
            out.rotation = Some(Rotation::Clear)
        })
    }
    pub fn rotation(axis: [u32; 3], degrees: u32) -> Self {
        Self::new(
            PaintField::Rotate,
            PaintValue::Rotation(axis, degrees),
            |out, [x, y], [z, angle], _| {
                out.rotation = Some(Rotation::Axis(
                    [x, y, z].map(f32::from_bits),
                    f32::from_bits(angle),
                ));
            },
        )
    }
    pub fn transform_origin(bits: [u32; 2], percent: u8) -> Self {
        Self::new(
            PaintField::TransformOrigin,
            PaintValue::Origin(bits, percent),
            |out, bits, [percent, _], basis| {
                let mut origin = ScaleOrigin::default();
                for i in 0..2 {
                    let value = f32::from_bits(bits[i]);
                    let (length, share) = if percent & (1 << i) != 0 {
                        (0., value)
                    } else {
                        (value, 0.)
                    };
                    origin.length[i] = length;
                    origin.percent[i] = share - 50.;
                    origin.at[i] = length + (share - 50.) * 0.01 * basis.size[i];
                }
                out.scale_origin = Some(origin);
            },
        )
    }
    pub fn skip_transition(layout: bool) -> Self {
        Self::new(
            PaintField::Transition,
            PaintValue::Fit(layout.into()),
            |out, [layout, _], _, _| out.skip_transition[usize::from(layout != 0)] = true,
        )
    }
    pub fn accent_color(accent: ScopeColor) -> Self {
        let (value, apply): (PaintValue, Apply) = match accent {
            ScopeColor::Role(role) => (PaintValue::Role(role), |p, v, _, _| {
                p.accent_color = Some(ScopeColor::Role(v[0] as u8))
            }),
            ScopeColor::Auto => (PaintValue::None, |p, _, _, _| {
                p.accent_color = Some(ScopeColor::Auto)
            }),
            ScopeColor::Inherit => (PaintValue::Current, |p, _, _, _| {
                p.accent_color = Some(ScopeColor::Inherit)
            }),
            ScopeColor::Pair(pair) => (PaintValue::Pair(pair), |p, v, _, _| {
                p.accent_color = Some(ScopeColor::Pair(v))
            }),
        };
        Self::new(PaintField::AccentColor, value, apply)
    }
    pub fn caret_role(role: u8) -> Self {
        Self::new(
            PaintField::CaretColor,
            PaintValue::Role(role),
            |p, v, _, _| {
                p.caret_color = Some(ScopeColor::Role(v[0] as u8));
            },
        )
    }
    pub fn caret_color(pair: Option<[u32; 2]>) -> Self {
        let (value, apply): (_, Apply) = match pair {
            Some(p) => (PaintValue::Pair(p), |o, p, _, _| {
                o.caret_color = Some(ScopeColor::Pair(p))
            }),
            None => (PaintValue::None, |o, _, _, _| {
                o.caret_color = Some(ScopeColor::Auto)
            }),
        };
        Self::new(PaintField::CaretColor, value, apply)
    }
}
