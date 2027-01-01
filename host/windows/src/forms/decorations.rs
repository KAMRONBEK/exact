use super::*;
use exact_core_engine::FieldDecoration;
use exact_windows_editor::{Decoration, SourceStyle};

pub(super) fn field<C: Sources>(
    host: &Host<C>,
    node: u32,
    text: &str,
) -> Option<Box<[Decoration]>> {
    let palette = host.palette_at(node);
    let inks = (palette.dark, palette.contrast().is_some());
    let several = multiline(host, node);
    shown(host.companion(), node, text, inks, several)
}

/// The same for a part of the text that starts at `start`, where only the shape of the letters
/// counts.
#[cfg(all(windows, feature = "tray"))]
pub(crate) fn shape(
    view: &display::paint::View<'_>,
    node: u32,
    (part, start): (&str, usize),
    several: bool,
) -> Option<Box<[Decoration]>> {
    let text = view.field_text(node);
    let runs = shown(view.companion, node, text, (false, false), several)?;
    visible(&runs, start, part, 255, false)
}

fn shown(
    companion: &exact_core_engine::TerminalCompanion,
    node: u32,
    text: &str,
    (dark, contrast): (bool, bool),
    several: bool,
) -> Option<Box<[Decoration]>> {
    let meta = companion.node(node)?;
    let spans = meta.preferences.as_ref()?.decorations.as_deref()?;
    let value = meta.value.as_deref()?;
    let adjusted;
    let spans = if value == text {
        spans
    } else {
        adjusted = reconcile(value, text, several, spans);
        &adjusted
    };
    Some(runs(text, spans, dark, contrast, several).into_boxed_slice())
}

/// Remove the same code units as fit before mapping a pending local edit.
/// Each CRLF collapses separately, even across several decorated lines.
fn reconcile(
    value: &str,
    text: &str,
    several: bool,
    spans: &[FieldDecoration],
) -> Vec<FieldDecoration> {
    let normalized = fit(value, several);
    let mut removed = Vec::new();
    if normalized.len() != value.len() {
        let mut cr = false;
        for (at, unit) in value.encode_utf16().enumerate() {
            if unit == 0 || unit == 13 && !several || unit == 10 && (!several || cr) {
                removed.push(at as u32);
            }
            cr = unit == 13;
        }
    }
    let edit = exact_schema::decorations::Edit::between(&normalized, text);
    spans
        .iter()
        .copied()
        .filter_map(|mut span| {
            span.range = span
                .range
                .map(|at| edit.boundary(at - removed.partition_point(|&pos| pos < at) as u32));
            (span.range[0] < span.range[1]).then_some(span)
        })
        .collect()
}

/// Sweep the endpoints in UTF-16 order. As on Linux, round a split surrogate
/// up to the next character and combine the active spans in declaration order.
fn runs(
    text: &str,
    spans: &[FieldDecoration],
    dark: bool,
    contrast: bool,
    several: bool,
) -> Vec<Decoration> {
    // Tokenizers usually emit disjoint spans in source order. The engine
    // has already clipped them, and every ASCII offset is a boundary.
    if spans.is_empty() {
        return Vec::new();
    }
    if text.is_ascii()
        && spans
            .windows(2)
            .all(|pair| pair[0].range[1] <= pair[1].range[0])
    {
        return spans
            .iter()
            .map(|span| {
                let [start, end] = span.range.map(|n| n as usize);
                combine(start..end, [*span], dark, contrast, several)
            })
            .collect();
    }
    let mut edges: Vec<_> = spans
        .iter()
        .enumerate()
        .flat_map(|(i, span)| span.range.map(|at| (at as usize, i)))
        .collect();
    edges.sort_unstable();
    let mut active = std::collections::BTreeSet::<usize>::new();
    let mut output = Vec::new();
    let mut chars = text.chars();
    let mut at = 0;
    for (edge, index) in edges {
        let start = at;
        while at < edge {
            let Some(ch) = chars.next() else { break };
            at += ch.len_utf16();
        }
        if start < at && !active.is_empty() {
            output.push(combine(
                start..at,
                active.iter().map(|&i| spans[i]),
                dark,
                contrast,
                several,
            ));
        }
        if !active.remove(&index) {
            active.insert(index);
        }
    }
    output
}

fn combine(
    range: std::ops::Range<usize>,
    spans: impl IntoIterator<Item = FieldDecoration>,
    dark: bool,
    contrast: bool,
    several: bool,
) -> Decoration {
    let mut run = Decoration {
        range,
        ..Default::default()
    };
    let mut style = SourceStyle::default();
    for span in spans {
        let flags = span.flags;
        if !contrast && flags & 1 != 0 {
            run.rgba = span.colour[dark as usize];
        }
        if !contrast && flags & 2 != 0 {
            style.background = span.background[dark as usize];
        }
        style.underline |= flags & 8 != 0;
        run.strike |= flags & 16 != 0;
        let slant = flags >> 8 & 3;
        if several && slant != 0 {
            run.italic = slant == 2;
            style.normal = !run.italic;
        }
        if several && flags >> 10 != 0 {
            style.weight = Some((flags >> 10) as u16);
        }
    }
    run.source = Some(style);
    run
}

/// DirectWrite counts from the first paragraph retained for this frame.
#[cfg(any(windows, test))]
pub(crate) fn visible(
    runs: &[Decoration],
    start: usize,
    text: &str,
    alpha: u32,
    disabled: bool,
) -> Option<Box<[Decoration]>> {
    let ink = |rgba| {
        if disabled {
            0
        } else {
            display::frame::faded(rgba, alpha)
        }
    };
    let first = runs.partition_point(|r| r.range.end <= start);
    if first == runs.len() {
        return None;
    }
    let end = start + text.encode_utf16().count();
    let runs: Box<[_]> = runs[first..]
        .iter()
        .take_while(|r| r.range.start < end)
        .map(|r| Decoration {
            range: r.range.start.max(start) - start..r.range.end.min(end) - start,
            rgba: ink(r.rgba),
            source: r.source.clone().map(|mut style| {
                style.background = ink(style.background);
                style
            }),
            ..r.clone()
        })
        .collect();
    (!runs.is_empty()).then_some(runs)
}

#[test]
fn same_overlaps_as_the_linux_field() {
    let span = |range, flags, light| FieldDecoration {
        range,
        flags,
        colour: [light, 9],
        background: [7, 9],
    };
    let spans = [
        span([2, 6], 1 | 2 << 8, 1),
        span([4, 9], 1 | 2 | 700 << 10, 2),
        span([5, 6], 1 << 3, 3),
    ];
    let ordered = [spans[0], span([6, 7], 1 | 700 << 10, 3)];
    assert_eq!(
        runs("1234567", &ordered, false, false, true),
        runs("123456é", &ordered, false, false, true)
    );
    let show = |dark, contrast| runs("😀abcéf", &spans, dark, contrast, true);
    let light = show(false, false);
    let clipped = visible(&light, 3, "bcé", 255, false).unwrap();
    assert_eq!(
        clipped.iter().map(|r| r.range.clone()).collect::<Vec<_>>(),
        [0..1, 1..2, 2..3]
    );
    assert!(visible(&light, 7, "next", 255, false).is_none());
    let ink = |r: &Decoration| {
        let style = r.source.as_ref().unwrap();
        (
            r.range.clone(),
            r.rgba,
            r.italic,
            style.background,
            style.weight,
            style.underline,
        )
    };
    assert_eq!(
        light.iter().map(ink).collect::<Vec<_>>(),
        [
            (2..4, 1, true, 0, None, false),
            (4..5, 2, true, 7, Some(700), false),
            (5..6, 2, true, 7, Some(700), true),
            (6..7, 2, false, 7, Some(700), false),
        ]
    );
    assert_eq!(
        ink(&show(true, false)[2]),
        (5..6, 9, true, 9, Some(700), true)
    );
    assert_eq!(
        ink(&show(false, true)[2]),
        (5..6, 0, true, 0, Some(700), true)
    );
}

#[cfg(any(windows, test))]
pub(crate) fn reusable(old: &[Decoration], current: &[Decoration]) -> bool {
    old == current && current.iter().all(|run| run.rgba as u8 == 0)
}

#[test]
fn field_ink_follows_opacity_and_disabled_state() {
    let run = Decoration {
        range: 0..1,
        rgba: 0xff0000ff,
        italic: true,
        source: Some(SourceStyle {
            background: 0xffcc0080,
            ..Default::default()
        }),
        ..Default::default()
    };
    for (disabled, ink, paper) in [(false, 0xff000080, 0xffcc0040), (true, 0, 0)] {
        let shown = visible(std::slice::from_ref(&run), 0, "a", 128, disabled).unwrap();
        assert_eq!(shown[0].rgba, ink);
        assert_eq!(shown[0].source.as_ref().unwrap().background, paper);
        assert!(shown[0].italic);
    }
}

#[test]
fn cached_layout_requires_matching_styles_and_no_target_brush() {
    let mut run = Decoration {
        range: 0..1,
        italic: true,
        ..Default::default()
    };
    assert!(reusable(&[run.clone()], &[run.clone()]));
    let italic = run.clone();
    run.italic = false;
    assert!(!reusable(&[italic], &[run.clone()]));
    run.rgba = 0x15803dff;
    assert!(!reusable(&[run.clone()], &[run]));
}

#[cfg(any(windows, test))]
pub(crate) fn replay<'a>(
    published: &'a str,
    written: Option<&'a str>,
    runs: &[Decoration],
) -> (&'a str, Vec<Decoration>) {
    let mut runs = runs.to_vec();
    let text = written.unwrap_or(published);
    if written.is_some() && !runs.is_empty() && published != text {
        let edit = exact_schema::decorations::Edit::between(published, text);
        let shift = |at: usize| edit.boundary(at as u32) as usize;
        for run in &mut runs {
            run.range = shift(run.range.start)..shift(run.range.end);
        }
        runs.retain(|r| !r.range.is_empty());
    }
    (text, runs)
}

#[test]
fn replay_keeps_the_comment_after_a_pending_insertion() {
    use exact_windows_editor::{draft::Draft, Document};
    let field = Field {
        session: 1,
        generation: 1,
        node: 4,
    };
    let mut ledger = Ledger::new(Some("old"));
    let mut draft = Draft::new(field, &ledger.publish());
    draft.edit(0..0, "😀");
    ledger.observe(Some("//a"));
    let published = ledger.publish();
    let written = draft.receive(&published, 100).unwrap();
    assert!(written.sent.is_some());
    let mut doc = Document::new(field, 0, &written.text).unwrap();
    let run = Decoration {
        range: 1..3,
        italic: true,
        ..Default::default()
    };
    let (text, runs) = replay(&published.text, Some(&written.text), &[run]);
    assert!(doc.decorate(text, runs).unwrap());
    assert_eq!(doc.decorations()[0].range, 3..5);
}

#[test]
fn a_single_line_keeps_its_font() {
    let span = FieldDecoration {
        range: [0, 1],
        flags: 1 | 2 << 8 | 700 << 10,
        colour: [9; 2],
        background: [0; 2],
    };
    let run = &runs("a", &[span], false, false, false)[0];
    assert!(!run.italic && run.source.as_ref().unwrap().weight.is_none());
    assert_eq!(run.rgba, 9);
}
