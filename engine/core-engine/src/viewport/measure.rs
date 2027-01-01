//! The kernel's request for a text that the layout measures.
use super::*;

/// The run style of a measured text before its own rows: the kernel's initial run style,
/// written out because building it from the style rows links the whole row table.
#[cfg(not(exact_core_no_std))]
pub(crate) fn measure_style() -> exact_schema::TextStyle {
    exact_schema::TextStyle::initial()
}

/// The paragraph of a measured text before its own rows: the kernel's initial paragraph,
/// with `strut` as its strut.
#[cfg(not(exact_core_no_std))]
pub(crate) fn measure_paragraph(strut: exact_schema::TextStyle) -> exact_schema::Paragraph {
    exact_schema::Paragraph::initial(strut)
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn paragraph_hyphens(value: u8) -> exact_schema::Hyphens {
    value
        .checked_sub(1)
        .and_then(exact_schema::Hyphens::from_wire)
        .unwrap_or_default()
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn compact_white_space(value: u8) -> exact_schema::WhiteSpace {
    use exact_schema::WhiteSpace::*;
    match value {
        1 => Nowrap,
        2 => Pre,
        3 => PreWrap,
        4 => PreLine,
        _ => Normal,
    }
}

#[cfg(not(exact_core_no_std))]
pub(crate) fn text_white_space(
    field: bool,
    markdown: bool,
    authored: exact_schema::WhiteSpace,
) -> exact_schema::WhiteSpace {
    if (field && !authored.preserves())
        || (markdown && authored == exact_schema::WhiteSpace::Normal)
    {
        exact_schema::WhiteSpace::PreWrap
    } else {
        authored
    }
}

/// The capitals that a face carries above its numeric bit.
#[cfg(not(exact_core_no_std))]
fn caps(numeric: u8) -> exact_schema::FontVariantCaps {
    exact_schema::FontVariantCaps::from_wire(numeric >> 1 & 3).unwrap_or_default()
}

/// The kernel's request for one run of resolved text: the size, effective weight and line
/// height the core resolved, on the default style.
#[cfg(not(exact_core_no_std))]
pub(crate) fn measure_points<const SELECT: u32>(
    platform: Box<dyn StyledPlatform>,
) -> MeasurePoints {
    use exact_schema::{
        AxisOffer, Direction, FontStyle, Language, OverflowWrap, Paragraph, TextAlign,
        TextMeasureRequest, TextOverflow, TextRun, TextStyle, TextWrapStyle, WhiteSpace,
    };
    let base = measure_style();
    let plain = measure_paragraph(base);
    Rc::new(move |r: &TextRequest<'_>| {
        #[cfg(exact_host_appkit)]
        if let Some((kind, size)) = r.control {
            use exact_core::layout_seam::LayoutKind;
            use exact_schema::text::ControlSample;
            let sample = match kind {
                LayoutKind::Button => ControlSample::Button,
                LayoutKind::Field => ControlSample::Field,
                LayoutKind::Select => ControlSample::Select,
                LayoutKind::Switch => ControlSample::Switch,
                LayoutKind::Checkbox => ControlSample::Checkbox,
                _ => return [0.; 3],
            };
            return platform.control_metrics(sample, size);
        }
        #[cfg(not(exact_core_product))]
        if r.slider {
            return [0., platform.slider_height(), 0.];
        }
        let style = TextStyle {
            font_size: r.size,
            font_weight: r.weight,
            font_style: FontStyle::from_wire(r.face.slant).unwrap_or_default(),
            font_family: r.face.family,
            font_variant_numeric: r.face.numeric & 1,
            font_variant_caps: caps(r.face.numeric),
            line_height: r.leading,
            letter_spacing: f32::from_bits(r.typography.spacing),
            // An editor draws what a person types in the system's language.
            language: if r.field {
                Language::default()
            } else {
                Language::from_bytes(r.typography.language.bytes())
            },
            ..base
        };
        let direction = match r.direction {
            exact_core_plan::Direction::Ltr => Direction::Ltr,
            exact_core_plan::Direction::Rtl => Direction::Rtl,
        };
        let alignment = r
            .alignment
            .checked_sub(1)
            .and_then(TextAlign::from_wire)
            .unwrap_or(TextAlign::Start);
        let hyphens = paragraph_hyphens(r.typography.hyphens);
        let single_run;
        let multi_runs;
        #[cfg(all(target_os = "linux", not(exact_no_markdown)))]
        let styled: Vec<_> = if SELECT & exact_core_plan::CARRIED != 0
            && r.markdown
            && r.runs.is_empty()
            && platform.styles_markdown()
        {
            let base = (r.size, r.weight, r.face.family, r.face.slant);
            let run = |piece: exact_markdown::Piece| {
                let (font_size, font_weight, font_family, slant) =
                    crate::carried::piece_face(&piece, base);
                let style = TextStyle {
                    font_size,
                    font_weight,
                    font_family,
                    font_style: FontStyle::from_wire(slant).unwrap_or_default(),
                    ..style
                };
                TextRun::new(hyphens.shown(piece.text.into()), style)
            };
            let pieces = crate::carried::markdown_pieces(r.text, r.transform);
            pieces.into_iter().map(run).collect()
        } else {
            Vec::new()
        };
        #[cfg(not(all(target_os = "linux", not(exact_no_markdown))))]
        let styled: [TextRun<'_>; 0] = [];
        let runs: &[TextRun<'_>] = if !styled.is_empty() {
            &styled
        } else if r.runs.is_empty() {
            #[cfg(exact_no_markdown)]
            let displayed = alloc::borrow::Cow::Borrowed(r.text);
            #[cfg(not(exact_no_markdown))]
            let displayed = if SELECT & exact_core_plan::CARRIED != 0 && r.markdown {
                alloc::borrow::Cow::Owned(crate::carried::markdown_text(r.text, r.transform))
            } else {
                alloc::borrow::Cow::Borrowed(r.text)
            };
            let shown = hyphens.shown(displayed);
            single_run = [TextRun::new(shown, style)];
            &single_run
        } else {
            multi_runs = r
                .runs
                .iter()
                .enumerate()
                .map(|(at, run)| {
                    let text = r.run_text(at, run);
                    let run_style = TextStyle {
                        font_size: run.size,
                        font_weight: run.weight,
                        font_style: FontStyle::from_wire(run.face.slant).unwrap_or_default(),
                        font_family: run.face.family,
                        font_variant_numeric: run.face.numeric & 1,
                        font_variant_caps: caps(run.face.numeric),
                        line_height: run.leading.or(r.leading),
                        letter_spacing: run.letter_spacing,
                        language: Language::from_bytes(run.language.bytes()),
                        ..base
                    };
                    #[cfg(target_os = "linux")]
                    let text = if platform.measures_room() {
                        text
                    } else {
                        let marked = text.strip_prefix('\u{fdd0}');
                        let body = marked.and_then(|text| text.split_once('\u{fdd0}'));
                        body.map_or(text, |(_, body)| body)
                    };
                    let shown = hyphens.shown(alloc::borrow::Cow::Borrowed(text));
                    TextRun::new(shown, run_style)
                })
                .collect::<Vec<_>>();
            &multi_runs
        };
        let request = TextMeasureRequest {
            runs,
            paragraph: Paragraph {
                strut: style,
                direction,
                text_align: alignment.physical(direction),
                line_clamp: r.typography.clamp,
                text_overflow: if r.typography.overflow != 0 {
                    TextOverflow::from_wire(r.typography.overflow).unwrap_or_default()
                } else if r.text_overflow == 1 {
                    TextOverflow::Ellipsis
                } else {
                    plain.text_overflow
                },
                overflow_wrap: OverflowWrap::from_wire(r.typography.overflow_wrap)
                    .unwrap_or_default(),
                text_box_trim: exact_schema::TextBoxTrim::from_wire(r.typography.text_box_trim())
                    .unwrap_or_default(),
                text_box_edge: exact_schema::TextBoxEdge::from_wire(r.typography.text_box_edge())
                    .unwrap_or_default(),
                writing_mode: exact_schema::WritingMode::from_wire(r.typography.writing_mode())
                    .unwrap_or_default(),
                text_wrap_style: TextWrapStyle::from_wire(r.typography.text_wrap_style)
                    .unwrap_or_default(),
                hyphens,
                white_space: text_white_space(
                    r.field,
                    r.markdown,
                    if r.typography.whitespace != 0 {
                        WhiteSpace::from_wire(r.typography.whitespace).unwrap_or_default()
                    } else {
                        compact_white_space(r.white_space)
                    },
                ),
                ..plain
            },
            width: if r.min_content {
                AxisOffer::MinContent
            } else if r.width.is_finite() {
                AxisOffer::Definite(r.width)
            } else {
                AxisOffer::MaxContent
            },
            height: AxisOffer::MaxContent,
            exclusions: &[],
            atoms: Default::default(),
        };
        let m = if r.single_line_field {
            platform.measure_single_line_field(&request)
        } else if r.bare_field {
            platform.measure_bare_field(&request)
        } else if r.field {
            platform.measure_field(&request)
        } else {
            platform.measure(&request)
        };
        [m.width, m.height, m.baseline]
    })
}

#[cfg(exact_core_no_std)]
pub(crate) fn measure_points<const SELECT: u32>(
    platform: Box<dyn StyledPlatform>,
) -> MeasurePoints {
    use exact_scene::text::{AxisOffer, Measurement, ResolvedStyle, TextRun};
    Rc::new(move |r: &TextRequest<'_>| {
        let single_run;
        let multi_runs;
        let runs: &[TextRun<'_>] = if r.runs.is_empty() {
            single_run = [TextRun::new(r.text, ResolvedStyle { font_size: r.size })];
            &single_run
        } else {
            multi_runs = r
                .runs
                .iter()
                .enumerate()
                .map(|(at, run)| {
                    TextRun::new(
                        r.run_text(at, run),
                        ResolvedStyle {
                            font_size: run.size,
                        },
                    )
                })
                .collect::<Vec<_>>();
            &multi_runs
        };
        let m = platform.measure(&Measurement {
            runs,
            width: if r.min_content {
                AxisOffer::MinContent
            } else if r.width.is_finite() {
                AxisOffer::Definite(r.width)
            } else {
                AxisOffer::MaxContent
            },
        });
        [m.width, m.height, m.baseline]
    })
}
