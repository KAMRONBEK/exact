//! Images that take a size from the box around them or from a ratio of their style.
use super::images::{drawing, loaded, UNLOADED};
use super::*;

/// The height around an image that fills its box becomes known and unknown again, and the image changes.
#[test]
fn an_image_fills_a_box_while_its_height_is_known() {
    let all = LengthValue::Percent(1.);
    let mut image = sized(all, all);
    image.leaf_sizing = LeafSizing::Replaced {
        ratio_from_host: true,
    };
    let [auto, high] = [LengthValue::Auto, px(90.)].map(|height| sized(px(120.), height));
    let mut least = auto.clone();
    least.min_size[1] = px(90.);
    let holder = node(auto.clone(), vec![Node(image, loaded(4, 2), vec![])]);
    let edits = [
        Edit::Style(1, high.clone()),
        Edit::Text(2, loaded(1, 3)),
        Edit::Style(1, least),
        Edit::Text(2, UNLOADED),
        Edit::Style(1, high),
        Edit::Text(2, loaded(6, 4)),
        Edit::Style(1, auto),
    ];
    assert_fresh(node(style(Display::Block), vec![holder]), &edits);
}

/// A style can give an image a ratio, take it back and give it another, in every container.
#[test]
fn an_image_follows_a_ratio_that_its_style_gives_and_takes_back() {
    let image = |ratio: Option<f32>, width: LengthValue| {
        let mut image = sized(width, LengthValue::Auto);
        image.aspect_ratio = ratio.map(|ratio| AspectRatio::new(ratio, 1.));
        image.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: ratio.is_none(),
        };
        image
    };
    let [all, half] = [1., 0.5].map(LengthValue::Percent);
    let edits = [
        Edit::Style(2, image(Some(4.), all)),
        Edit::Text(2, loaded(1, 3)),
        Edit::Style(2, image(Some(0.5), half)),
        Edit::Text(2, UNLOADED),
        Edit::Style(2, image(None, half)),
        Edit::Text(2, loaded(6, 4)),
        Edit::Style(2, image(Some(1.), px(50.))),
    ];
    let containers = [
        style(Display::Block),
        flex(FlexDirection::Row),
        flex(FlexDirection::Column),
        grid(Display::Grid, 2),
    ];
    for container in containers {
        let photo = Node(image(None, all), loaded(4, 2), vec![]);
        let list = node(
            container,
            vec![photo, node(sized(px(20.), px(50.)), vec![])],
        );
        assert_fresh(node(style(Display::Block), vec![list]), &edits);
    }
}

/// A ratio of zero is no ratio (CSS Values 4 §5.7), and an image that loads brings its own.
#[test]
fn a_ratio_of_zero_gives_an_image_no_size() {
    for direction in [FlexDirection::Row, FlexDirection::Column] {
        let mut photo = style(Display::Block);
        photo.aspect_ratio = Some(AspectRatio::new(0., 1.));
        photo.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: false,
        };
        let row = node(flex(direction), vec![Node(photo, UNLOADED, vec![])]);
        let edits = [drawing(13, 8), UNLOADED, loaded(4, 2)].map(|source| Edit::Text(2, source));
        assert_fresh(node(style(Display::Block), vec![row]), &edits);
    }
}

/// A scrollbar takes its room from the height that the ratio of an image reads.
#[test]
fn an_image_with_a_ratio_and_a_scrollbar_has_one_width_in_every_layout() {
    let mut photo = sized(LengthValue::Percent(1.), px(90.));
    photo.box_sizing = BoxSizing::ContentBox;
    photo.aspect_ratio = Some(AspectRatio::new(2., 1.));
    photo.leaf_sizing = LeafSizing::Replaced {
        ratio_from_host: false,
    };
    photo.overflow = [Overflow::Hidden, Overflow::Scroll];
    photo.scrollbar_gutter.bottom = units(12);
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    column.grid_item.justify_self = GridAlignment::Standard(AlignSelf::End);
    for width in [LengthValue::Percent(1.), LengthValue::Auto] {
        photo.size[0] = width;
        let mut lower = photo.clone();
        lower.size[1] = px(50.);
        let image = Node(photo.clone(), loaded(3, 2), vec![]);
        let inside = node(style(Display::Block), vec![image]);
        let inside = node(style(Display::Block), vec![inside]);
        let root = node(
            style(Display::Block),
            vec![node(column.clone(), vec![inside])],
        );
        assert_fresh(root, &[Edit::Style(4, lower)]);
    }
}

/// Square tiles around an image or a box that reads their height. The first layout, and one for a new
/// gap, cost what they do around a box of a given height.
#[test]
fn a_grid_of_photos_costs_what_one_of_plain_boxes_does() {
    let whole = LengthValue::Percent(1.);
    let photo = || {
        let mut photo = sized(whole, whole);
        photo.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: true,
        };
        Node(photo, loaded(4, 2), vec![])
    };
    let contents: [&dyn Fn() -> Node; 3] =
        [&|| node(sized(px(20.), px(20.)), vec![]), &photo, &|| {
            node(sized(LengthValue::Auto, LengthValue::Percent(0.5)), vec![])
        }];
    let photos = |gap| {
        let mut photos = style(Display::Grid);
        photos.grid.columns = vec![GridTrackSize::Fr(1.); 3];
        photos.gap = [px(gap); 2];
        photos
    };
    let work = contents.map(|content| {
        let mut tile = style(Display::Block);
        tile.aspect_ratio = Some(AspectRatio::new(1., 1.));
        let tiles = (0..24).map(|_| node(tile.clone(), vec![content()]));
        let root = block(vec![node(photos(0.), tiles.collect())]);
        let edits = [2., 5., 2.].map(|gap| Edit::Style(1, photos(gap)));
        let [work, _] = assert_fresh(root, &edits);
        work
    });
    assert_eq!([&work[1], &work[2]], [&work[0]; 2]);
}

/// A square tile that is a flex container around an image. Padding above or below counts for its
/// content width through the ratio, whichever path answers after an edit.
#[test]
fn padding_that_the_ratio_of_a_tile_takes_in_counts_for_its_width() {
    let photo = |mut s: BoxStyle, width, height| {
        s.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: true,
        };
        Node(s, loaded(width, height), vec![])
    };
    let all = LengthValue::Percent(1.);
    for (above, left) in [
        (LengthValue::Percent(0.3), px(6.)),
        (px(18.), px(6.)),
        (px(6.), px(18.)),
    ] {
        let mut tile = flex(FlexDirection::Row);
        tile.aspect_ratio = Some(AspectRatio::new(1., 1.));
        tile.box_sizing = BoxSizing::BorderBox;
        (tile.padding[0], tile.padding[3]) = (above, left);
        let plain = photo(style(Display::Block), 6, 2);
        let tiles = vec![
            node(flex(FlexDirection::Row), vec![plain]),
            node(tile, vec![photo(sized(all, all), 4, 2)]),
        ];
        let mut photos = style(Display::Grid);
        photos.grid_container.justify_items = GridAlignment::Standard(AlignSelf::Start);
        let mut square = photos.clone();
        square.aspect_ratio = Some(AspectRatio::new(1., 1.));
        let root = block(vec![node(
            style(Display::Grid),
            vec![node(photos.clone(), tiles)],
        )]);
        let square = || Edit::Style(2, square.clone());
        for edits in [
            vec![square(), Edit::Window(150)],
            vec![Edit::Window(150), square()],
            vec![Edit::AtOnce(vec![square(), Edit::Window(150)])],
            vec![square(), Edit::Style(2, photos.clone()), Edit::Window(150)],
        ] {
            assert_fresh(root.clone(), &edits);
        }
    }
}

/// Padding and a border cost a square tile nothing, in its first layout and in edits of its content.
#[test]
fn a_tile_with_padding_costs_what_one_without_does() {
    let content = |height| sized(px(20.), px(height));
    for tile in [style(Display::Block), flex(FlexDirection::Column)] {
        let work = [
            None,
            Some(BoxSizing::BorderBox),
            Some(BoxSizing::ContentBox),
        ]
        .map(|edges| {
            let mut tile = tile.clone();
            tile.aspect_ratio = Some(AspectRatio::new(1., 1.));
            if let Some(sizing) = edges {
                (tile.box_sizing, tile.padding) = (sizing, [px(8.); 4]);
                tile.border.top = units(1);
                tile.border.left = units(1);
            }
            let mut photos = style(Display::Grid);
            photos.grid.columns = vec![GridTrackSize::Fr(1.); 3];
            let tiles = (0..24).map(|_| node(tile.clone(), vec![node(content(20.), vec![])]));
            let root = block(vec![node(photos, tiles.collect())]);
            let edits = [30., 12.].map(|height| Edit::Style(3, content(height)));
            let [work, _] = assert_fresh(root, &edits);
            work
        });
        assert_eq!([&work[1], &work[2]], [&work[0]; 2]);
    }
}
