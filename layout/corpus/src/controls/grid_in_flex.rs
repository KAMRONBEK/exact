use super::inline::{browser_matches_capture, matches_browser, parent};
use crate::{
    document::Node,
    property::{Breadth, Extent, Floor, Property as P, Size, Template, Track},
};
use exact_layout::{Display, FlexDirection, Overflow, WhiteSpace};

const FAMILY: &str = "grid-in-flex";

fn cases() -> Vec<(String, Node)> {
    let text = |s: &str| Node {
        text: s.into(),
        ..Node::default()
    };
    let row = |children| parent(children).with(P::Display(Display::Flex));
    let title = text("A long title that must give up space to a count")
        .with(P::WhiteSpace(WhiteSpace::Nowrap))
        .with(P::Overflow(Overflow::Hidden));
    let column = parent(vec![title.clone()])
        .with(P::Display(Display::Flex))
        .with(P::FlexDirection(FlexDirection::Column));
    let track = Track::MinMax(Floor::Length(Extent::Px(0)), Breadth::MAX_CONTENT);
    let grid = parent(vec![title])
        .with(P::Display(Display::Grid))
        .with(P::GridColumns(Template::tracks(vec![track])));
    let page = |piece, count, width| {
        row(vec![piece, text(count)])
            .with(P::Width(Size::Px(width)))
            .with(P::FontSize(10))
    };
    let mut cases = vec![("natural width".into(), page(grid.clone(), "1234", 600))];
    for (name, piece) in [("column", column), ("grid", grid)] {
        for depth in [0, 1, 3] {
            let nested = (0..depth).fold(piece.clone(), |child, _| row(vec![child]));
            for count in ["7", "1234"] {
                cases.push((
                    format!("{name}, {depth} rows, count {count}"),
                    page(nested.clone(), count, 240),
                ));
            }
        }
    }
    cases
}

#[test]
#[ignore = "requires the pinned browser and font"]
fn browser_grid_in_flex() {
    browser_matches_capture(FAMILY, &cases());
}

#[test]
fn grid_in_flex_matches() {
    matches_browser(FAMILY, &cases());
}
