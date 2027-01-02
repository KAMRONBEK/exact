//! The boxes of the elements in a paragraph, in its own lines and in both presenters.
use super::*;
use pango::prelude::FontMapExt;

const FIRST: Target = Target {
    visit: 1,
    node: 2,
    generation: 3,
};

fn span(start: usize, end: usize) -> Span {
    Span {
        target: FIRST,
        start: start as i32,
        end: end as i32,
        hears: true,
        passes: false,
        crosses: false,
        word: None,
        paint: Paint {
            background_light: 0xff,
            top: 1.,
            right: 1.,
            bottom: 1.,
            left: 1.,
            top_left_x: 4.,
            top_right_x: 4.,
            ..Default::default()
        },
    }
}

fn layout(text: &str, width: f32) -> pango::Layout {
    let layout = pango::Layout::new(&pangocairo::FontMap::default().create_context());
    layout.set_text(text);
    layout.set_width(crate::shaped::units(width));
    layout
}

fn lines(layout: &pango::Layout) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut iter = layout.iter();
    loop {
        let left = 12. + px(iter.line_extents().1.x());
        lines.push((iter.line_readonly().unwrap(), left, px(iter.baseline())));
        if !iter.next_line() {
            return lines;
        }
    }
}

#[test]
fn a_wrapped_element_has_a_box_in_each_line_that_is_open_at_the_cuts() {
    for (text, from, rtl) in [
        ("before one two three", 7, false),
        ("לפני אחד שניים שלושה", "לפני ".len(), true),
    ] {
        let layout = layout(text, 48.);
        let (lines, spans) = (lines(&layout), [span(from, text.len())]);
        let boxes = fragments(text, &lines, &spans);
        assert!(boxes.len() >= 2, "{text}: {}", boxes.len());
        assert!(boxes.windows(2).all(|b| b[0].rect.y < b[1].rect.y));
        for (i, f) in boxes.iter().enumerate() {
            let ends = [i > 0, i + 1 < boxes.len()];
            assert_eq!(
                f.open,
                if rtl { [ends[1], ends[0]] } else { ends },
                "{text} {i}"
            );
            assert_eq!(f.paint().left, if f.open[0] { 0. } else { 1. });
            assert_eq!(f.paint().top_right_x, if f.open[1] { 0. } else { 4. });
            let mut hit = Hits::new();
            let (x, y) = (f64::from(f.rect.x), f64::from(f.rect.y + f.rect.h / 2));
            hits(&boxes, (x, y), &mut hit);
            assert!(hit == [(FIRST, f.rect)], "{text} {i}: {} hits", hit.len());
            hit.clear();
            hits(&boxes, (x, f64::from(f.rect.y)), &mut hit);
            assert_eq!(hit.len(), 1, "{text} {i}");
            hit.clear();
            hits(&boxes, (x - 1., y), &mut hit);
            assert!(hit.is_empty());
        }
    }
}

#[test]
fn the_box_of_an_element_ends_before_an_ellipsis_and_ignores_the_line_height() {
    let text = "A build that is ready for the last review of the year";
    let layout = layout(text, 120.);
    layout.set_ellipsize(pango::EllipsizeMode::End);
    let attrs = pango::AttrList::new();
    let spans = [span(2, text.len())];
    let near = fragments(text, &lines(&layout), &spans)[0].rect;
    attrs.insert(pango::AttrInt::new_line_height_absolute(
        crate::shaped::units(60.),
    ));
    layout.set_attributes(Some(&attrs));
    let lines = lines(&layout);
    let [only] = &fragments(text, &lines, &spans)[..] else {
        panic!("one line has one box")
    };
    assert_eq!(only.open, [false, true]);
    assert_eq!((only.rect.w, only.rect.h), (near.w, near.h));
    let right = lines[0].1 + px(lines[0].0.extents().1.width());
    assert!(f64::from(only.rect.x + only.rect.w) < right - 4.);
}

#[test]
fn the_pointer_leaves_one_line_of_an_element_for_the_next() {
    let (tx, rx) = mpsc::channel();
    let (one, two) = (Rect::new(40, 0, 30, 18), Rect::new(0, 20, 60, 18));
    let mut under = Hits::new();
    let steps = [
        vec![(FIRST, one)],
        vec![(FIRST, one)],
        vec![(FIRST, two)],
        vec![],
    ];
    for next in steps {
        crossing(&tx, &mut under, next, |_, _, _| None);
    }
    let heard = rx.try_iter().map(|action| match action {
        Action::Hover(t, at, None) if t == FIRST => at,
        _ => panic!("only the element hears"),
    });
    let expected = [Some([40., 0., 30., 18.]), Some([0., 20., 60., 18.]), None];
    assert!(heard.eq(expected));
}
