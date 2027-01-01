//! Grids that scroll by scrollbars which take no room.
use super::*;

/// The content fits after some edits and not after others. Each edit costs what it does in a grid
/// that hides what does not fit.
#[test]
fn a_grid_scrolls_while_its_content_does_not_fit() {
    let page = |overflow| {
        let mut scroller = grid(Display::Grid, 2);
        scroller.overflow = overflow;
        scroller.max_size[1] = px(40.);
        let item = |height| node(sized(LengthValue::Auto, px(height)), vec![]);
        let scroller = node(scroller, vec![item(80.), item(10.)]);
        node(style(Display::Block), vec![scroller, item(5.)])
    };
    let item = |width, height| Edit::Style(2, sized(width, px(height)));
    let edits = [
        item(LengthValue::Auto, 20.),
        item(LengthValue::Auto, 60.),
        item(px(400.), 10.),
        Edit::Window(900),
        item(LengthValue::Auto, 10.),
        Edit::Window(200),
        Edit::Add(1, sized(LengthValue::Auto, px(70.))),
        Edit::Remove(5),
    ];
    let hidden = assert_fresh(page([Overflow::Hidden; 2]), &edits);
    for overflow in [
        [Overflow::Auto; 2],
        [Overflow::Auto, Overflow::Hidden],
        [Overflow::Hidden, Overflow::Scroll],
    ] {
        assert_eq!(assert_fresh(page(overflow), &edits), hidden, "{overflow:?}");
    }
}
