//! Grids of photos: equal columns, and items as wide as their column whose ratio gives them a height.
//! The boxes are Chromium's. It sizes the columns again from the widths that the ratios give the items
//! in their rows (CSS Grid 2 §12.1, step 3), also where a row does not stretch an item. Firefox does not.
use super::*;

fn tile(width: f32, height: f32) -> BoxStyle {
    let mut s = style(Display::Block);
    s.size[0] = LengthValue::Percent(1.);
    s.aspect_ratio = Some(AspectRatio::new(width, height));
    s
}

fn fitting_tile() -> BoxStyle {
    BoxStyle {
        size: [LengthValue::Auto; 2],
        ..tile(1., 1.)
    }
}

fn of_height(height: f32) -> BoxStyle {
    let mut s = style(Display::Block);
    s.size[1] = px(height);
    s
}

fn grid(columns: usize, gap: f32) -> BoxStyle {
    let mut s = style(Display::Grid);
    s.grid.columns = vec![GridTrackSize::Fr(1.); columns];
    s.gap = [px(gap); 2];
    s
}

fn empty(styles: impl IntoIterator<Item = BoxStyle>) -> Vec<Node> {
    styles.into_iter().map(|s| node(s, vec![])).collect()
}

/// Two photos beside a box that makes their row higher than they are.
fn beside(height: f32) -> Node {
    let items = [fitting_tile(), tile(1., 1.), of_height(height)];
    node(grid(3, 2.), empty(items))
}

fn flex(direction: FlexDirection) -> BoxStyle {
    let mut s = style(Display::Flex);
    s.flex_direction = direction;
    s
}

#[test]
fn a_higher_box_in_the_row_of_photos_widens_their_columns() {
    let wide = [
        [0., 0., 320., 150.],
        [0., 0., 150., 150.],
        [152., 0., 150., 150.],
        [304., 0., 16., 150.],
    ];
    let within = |s: BoxStyle| node(s, vec![beside(150.)]);
    for around in [style(Display::Block), flex(FlexDirection::Column)] {
        let boxes = [&[[0., 0., 320., 150.]], &wide[..]].concat();
        assert_boxes(within(around), &boxes);
    }
    // Only an automatic minimum follows the ratio.
    let mut items = [fitting_tile(), tile(1., 1.), of_height(150.)];
    items[0].min_size[0] = px(0.);
    let narrow = [
        [0., 0., 320., 150.],
        [0., 0., 83., 83.],
        [85., 0., 150., 150.],
        [237., 0., 83., 150.],
    ];
    assert_boxes(node(grid(3, 2.), empty(items)), &narrow);
}

#[test]
fn photos_keep_their_columns_equal_to_a_part_of_a_unit() {
    let of = |v: i32| v as f32 / 64.;
    let mut boxes = vec![[0., 0., 320., of(8115)]];
    boxes.extend((0..6).map(|i| [of(i % 5 * 4122), of(i / 5 * 4122), of(3994), of(3994)]));
    let photos = || node(grid(5, 2.), empty(vec![tile(1., 1.); 6]));
    assert_boxes(photos(), &boxes);
}

/// A grid of empty photos asks for no width, unless a flex container gives it a height.
#[test]
fn empty_photos_have_a_width_only_from_a_height() {
    let mut row = flex(FlexDirection::Row);
    let photos = |s| node(s, empty(vec![tile(1., 1.); 4]));
    let gaps = [
        [0., 0., 320., 2.],
        [0., 0., 2., 2.],
        [0., 0., 0., 0.],
        [2., 0., 0., 0.],
        [0., 2., 0., 0.],
        [2., 2., 0., 0.],
    ];
    assert_boxes(node(row.clone(), vec![photos(grid(2, 2.))]), &gaps);
    let square = [0., 0., 50., 50.];
    let one = |s| node(s, empty([fitting_tile()]));
    row.size[1] = px(50.);
    let boxes = [[0., 0., 320., 50.], square, square];
    assert_boxes(node(row, vec![one(grid(1, 0.))]), &boxes);
    let mut based = grid(1, 0.);
    (based.flex_basis, based.align_self) = (px(50.), AlignSelf::Start);
    let column = flex(FlexDirection::Column);
    assert_boxes(node(column, vec![one(based)]), &boxes);
}

/// A grid between the row and the photos passes the row's height on.
#[test]
fn a_height_reaches_photos_through_a_grid() {
    for photo in [fitting_tile(), tile(1., 1.)] {
        let mut row = flex(FlexDirection::Row);
        row.size[1] = px(50.);
        let photos = node(grid(1, 0.), empty([photo]));
        let square = [0., 0., 50., 50.];
        let boxes = [[0., 0., 320., 50.], square, square, square];
        let between = node(style(Display::Grid), vec![photos]);
        assert_boxes(node(row, vec![between]), &boxes);
    }
}

/// The ratios cost no layouts beyond those of boxes with a height, also in a column that stretches
/// the grid, and where the columns share a part of a unit.
#[test]
fn a_photo_is_laid_out_once() {
    let work = |around, item: BoxStyle| {
        let photos = node(grid(8, 2.), empty(vec![item; 64]));
        solve_and_charge(&node(around, vec![photos]), u32::MAX).1
    };
    for mut around in [style(Display::Block), flex(FlexDirection::Column)] {
        for width in [320., 320.1] {
            around.size[0] = px(width);
            let [photos, boxes] =
                [tile(1., 1.), of_height(38.)].map(|item| work(around.clone(), item));
            assert_eq!(photos, boxes);
        }
    }
}

/// The width of a photo follows from the height that its content has in the first columns, so an
/// edit in it sizes the columns again.
#[test]
fn an_edit_in_a_photo_that_widens_its_column_moves_the_column() {
    let page = |height| {
        let photo = node(tile(1., 1.), vec![node(of_height(height), vec![])]);
        node(grid(4, 0.), vec![photo])
    };
    for (height, next) in [(160., 144.), (144., 160.), (160., 20.), (20., 160.)] {
        assert_edit(page(height), &[0, 0], of_height(next));
    }
}

#[test]
fn edits_and_resizes_of_photo_grids_give_a_fresh_layout() {
    for around in [style(Display::Block), flex(FlexDirection::Column)] {
        let page = |height| node(around.clone(), vec![beside(height)]);
        for (height, next) in [(150., 30.), (30., 150.), (150., 200.)] {
            assert_edit(page(height), &[0, 2], of_height(next));
        }
        for height in [30., 150.] {
            for edited in [tile(4., 3.), fitting_tile(), of_height(20.)] {
                assert_edit(page(height), &[0, 1], edited);
            }
            for width in [200., 267., 319.] {
                let mut resized = around.clone();
                resized.size[0] = px(width);
                assert_edit(page(height), &[], resized);
            }
        }
    }
}

/// The last row of five is not full in six photos. A photo that clips or that its row does not
/// stretch takes no width from the row.
#[test]
fn resizes_share_the_part_of_a_unit_as_a_fresh_layout_does() {
    let clipped = BoxStyle {
        overflow: [Overflow::Hidden; 2],
        ..tile(1., 1.)
    };
    let aligned = BoxStyle {
        align_self: AlignSelf::Stretch,
        ..tile(1., 1.)
    };
    for last in [tile(1., 1.), clipped, aligned] {
        for count in [6, 10] {
            for width in [101., 267., 319., 358.] {
                let mut photos = vec![tile(1., 1.); count];
                photos[count - 1] = last.clone();
                let page = node(
                    style(Display::Block),
                    vec![node(grid(5, 2.), empty(photos))],
                );
                let mut resized = style(Display::Block);
                resized.size[0] = px(width);
                assert_edit(page, &[], resized);
            }
        }
    }
}

/// Where a grid has a greatest height, the row of a photo that clips can shrink to nothing.
#[test]
fn a_row_of_a_clipped_photo_shrinks_in_a_greatest_height() {
    let mut photo = tile(1., 1.);
    photo.overflow = [Overflow::Hidden; 2];
    let mut photos = grid(2, 0.);
    photos.grid.columns = vec![GridTrackSize::Length(px(40.)); 2];
    photos.max_size[1] = px(29.);
    let around = node(
        style(Display::Grid),
        vec![node(photos, empty(vec![photo; 4]))],
    );
    let mut row = flex(FlexDirection::Row);
    (row.size[0], row.size[1]) = (px(100.), px(120.));
    let mut resized = row.clone();
    resized.size[0] = px(90.);
    assert_edit(node(row, vec![around]), &[], resized);
}

/// A photo in the widest column holds it, and the other columns share the rest anew.
#[test]
fn a_photo_beside_other_boxes_holds_its_column() {
    let items = || empty([of_height(18.), tile(1., 1.), of_height(18.)]);
    let around = |width| {
        let mut around = style(Display::Block);
        around.size[0] = px(width);
        around
    };
    let [narrow, wide, next] = [166.65625, 166.671875, 333.328125];
    let boxes = [
        [0., 0., 500., wide],
        [0., 0., 500., wide],
        [0., 0., narrow, 18.],
        [narrow, 0., wide, wide],
        [next, 0., narrow, 18.],
    ];
    let page = |width| node(around(width), vec![node(grid(3, 0.), items())]);
    assert_boxes(page(500.), &boxes);
    assert_edit(page(400.), &[], around(500.));
}

/// A column with a block that auto margins make as wide as its content, a grid of these columns.
fn board(columns: usize, least: f32, tiles: Vec<Node>) -> Node {
    let mut grid = grid(columns, 0.);
    let track = GridTrackSize::MinMax(Box::new((
        GridTrackSize::Length(px(least)),
        GridTrackSize::Fr(1.),
    )));
    grid.grid.columns.fill(track);
    let mut fitting = style(Display::Block);
    (fitting.margin[1], fitting.margin[3]) = (LengthValue::Auto, LengthValue::Auto);
    let mut around = flex(FlexDirection::Column);
    around.size[0] = px(1000.);
    node(around, vec![node(fitting, vec![node(grid, tiles)])])
}

/// The boxes of a [`board`] of these columns, before those of its tiles.
fn around_tiles(width: f32, height: f32) -> Vec<[f32; 4]> {
    vec![
        [0., 0., 1000., height],
        [(1000. - width) / 2., 0., width, height],
        [0., 0., width, height],
    ]
}

/// Every column is as wide as the widest text, wherever `order` puts it. The boxes are also Firefox's.
#[test]
fn the_widest_text_in_a_square_sizes_equal_columns() {
    let ordered = |order| BoxStyle {
        order,
        ..tile(1., 1.)
    };
    for (least, side) in [(0., 200.), (250., 250.)] {
        for orders in [[0, 0, 0], [2, -1, 2], [1, 1, 0]] {
            let mut tiles = Vec::from(orders.map(|order| text(ordered(order))));
            tiles.push(node(ordered(3), vec![]));
            let mut boxes = around_tiles(3. * side, 2. * side);
            boxes
                .extend((0..4).map(|i| [(i % 3) as f32 * side, (i / 3) as f32 * side, side, side]));
            assert_boxes(board(3, least, tiles), &boxes);
        }
    }
}

/// A square over two columns needs half of its width in each. The boxes are Chromium's.
#[test]
fn a_square_over_two_columns_halves_its_width_between_them() {
    let mut over = tile(1., 1.);
    over.grid_item.placement[0][1] = GridLine::Span(2);
    let mut boxes = around_tiles(200., 200.);
    boxes.push([0., 0., 200., 200.]);
    assert_boxes(board(2, 0., vec![text(over)]), &boxes);
}

/// A text in one of two columns sets the size of a fraction, and so the other's width. The boxes are
/// Chromium's.
#[test]
fn a_text_in_a_square_sizes_a_column_of_half_its_fraction() {
    let mut page = board(2, 0., vec![text(tile(1., 1.))]);
    page.2[0].2[0].0.grid.columns[0] = GridTrackSize::MinMax(Box::new((
        GridTrackSize::Length(px(0.)),
        GridTrackSize::Fr(2.),
    )));
    let mut boxes = around_tiles(300., 200.);
    boxes.push([0., 0., 200., 200.]);
    assert_boxes(page, &boxes);
}

/// What does not leave the width to the texts alone, in Chromium's boxes: a height of the grid, of
/// its rows or between its insets, and a box beside the squares that is higher than they are.
#[test]
fn a_higher_row_widens_the_columns_of_squares_with_texts() {
    let squares = || vec![text(tile(1., 1.)), text(tile(1., 1.))];
    let [mut high, mut rows] = [(); 2].map(|()| board(2, 0., squares()));
    high.2[0].2[0].0.size[1] = px(260.);
    rows.2[0].2[0].0.grid.rows = vec![GridTrackSize::Length(px(260.))];
    let beside = vec![text(tile(1., 1.)), node(of_height(260.), vec![])];
    let mut between_insets = board(2, 0., squares()).2.remove(0).2.remove(0);
    between_insets.0.position = Position::Absolute;
    (between_insets.0.inset[0], between_insets.0.inset[2]) = (px(0.), px(0.));
    let holder = BoxStyle {
        size: [px(1000.), px(260.)],
        ..style(Display::Block)
    };
    let mut boxes = around_tiles(520., 260.);
    boxes.extend([[0., 0., 260., 260.], [260., 0., 260., 260.]]);
    for page in [high, rows, board(2, 0., beside)] {
        assert_boxes(page, &boxes);
    }
    boxes.remove(0);
    boxes[0] = [0., 0., 1000., 260.];
    assert_boxes(node(holder, vec![between_insets]), &boxes);
}

/// A tile as wide as its column, around `kids`.
fn tile_around(kids: Vec<Node>) -> Node {
    node(fitting_tile(), kids)
}

fn given(width: f32, height: f32) -> Node {
    node(sized(px(width), px(height)), vec![])
}

fn sized(width: LengthValue, height: LengthValue) -> BoxStyle {
    BoxStyle {
        size: [width, height],
        ..style(Display::Block)
    }
}

/// An image of 40 by 20 by nature, of these parts of the box around it.
fn part(width: f32, height: f32) -> Node {
    let size = [width, height].map(LengthValue::Percent);
    let mut part = image(sized(size[0], size[1]));
    // Only its source gives it a ratio.
    part.0.aspect_ratio = None;
    part
}

const SHARE: f32 = 6742. / 64.;

/// Three columns hold `tile`, one with a box of 9 by 9, and an empty one. All are squares of `edge`.
fn assert_tiles(tile: Node, edge: f32, inside: &[[f32; 4]]) {
    let tiles = vec![tile, tile_around(vec![given(9., 9.)]), tile_around(vec![])];
    let square = |i: f32| [i * (edge + 2.), 0., edge, edge];
    let mut boxes = vec![[0., 0., 320., edge], square(0.)];
    boxes.extend(inside);
    boxes.extend([square(1.), [0., 0., 9., 9.], square(2.)]);
    assert_boxes(node(grid(3, 2.), tiles), &boxes);
}

#[test]
fn a_tile_of_automatic_width_is_as_wide_as_its_column() {
    let high = SHARE / 2.;
    assert_tiles(
        tile_around(vec![given(48., 60.)]),
        SHARE,
        &[[0., 0., 48., 60.]],
    );
    let percents = vec![node(
        sized(LengthValue::Auto, LengthValue::Percent(0.5)),
        vec![],
    )];
    assert_tiles(tile_around(percents), SHARE, &[[0., 0., SHARE, high]]);
    let mut margins = sized(px(20.), px(30.));
    (margins.margin[0], margins.margin[2]) = (px(10.), px(10.));
    let margins = vec![node(margins, vec![])];
    assert_tiles(tile_around(margins), SHARE, &[[0., 10., 20., 30.]]);
    // Its content is higher or wider than the share of the column.
    let wide = tile_around(vec![given(20., 130.)]);
    assert_tiles(wide, 130., &[[0., 0., 20., 130.]]);
    let wide = tile_around(vec![given(150., 20.)]);
    assert_tiles(wide, 150., &[[0., 0., 150., 20.]]);
    // A minimum height of its own is the least: what is in the tile sticks out.
    let mut low = fitting_tile();
    low.min_size[1] = px(0.);
    let low = node(low, vec![given(20., 130.)]);
    assert_tiles(low, SHARE, &[[0., 0., 20., 130.]]);
}

/// An image of percentages gives its tile no least width, unless it has a minimum.
#[test]
fn an_image_fills_a_tile_of_automatic_width() {
    let whole = [0., 0., SHARE, SHARE];
    assert_tiles(tile_around(vec![part(1., 1.)]), SHARE, &[whole]);
    for display in [FlexDirection::Row, FlexDirection::Column].map(flex) {
        let mut tile = display;
        tile.aspect_ratio = Some(AspectRatio::new(1., 1.));
        assert_tiles(node(tile, vec![part(1., 1.)]), SHARE, &[whole]);
    }
    let mut least = part(1., 1.);
    least.0.min_size[0] = px(130.);
    assert_tiles(tile_around(vec![least]), 130., &[[0., 0., 130., 130.]]);
    let mut natural = part(1., 1.);
    natural.0.size[1] = LengthValue::Auto;
    let half = [0., 0., SHARE, SHARE / 2.];
    assert_tiles(tile_around(vec![natural]), SHARE, &[half]);
    let mut padded = fitting_tile();
    (padded.padding, padded.box_sizing) = ([px(8.); 4], BoxSizing::BorderBox);
    let inside = [8., 8., SHARE - 16., SHARE - 16.];
    assert_tiles(node(padded, vec![part(1., 1.)]), SHARE, &[inside]);
}

/// A tile that its column does not stretch is as wide as its content.
#[test]
fn an_aligned_tile_is_as_wide_as_its_content() {
    let mut around = grid(3, 2.);
    around.grid_container.justify_items = GridAlignment::Standard(AlignSelf::Start);
    let tiles = vec![
        tile_around(vec![given(48., 20.)]),
        tile_around(vec![given(20., 20.)]),
    ];
    let boxes = [
        [0., 0., 320., 48.],
        [0., 0., 48., 48.],
        [0., 0., 48., 20.],
        [6869. / 64., 0., 48., 48.],
        [0., 0., 20., 20.],
    ];
    assert_boxes(node(around, tiles), &boxes);
    // Aligned in both axes, and around nothing too.
    for (kids, edge) in [(vec![], 0.), (vec![given(48., 20.)], 48.)] {
        let mut around = grid(2, 0.);
        around.align_items = AlignItems::FlexStart;
        around.grid_container.align_items = GridAlignment::Standard(AlignSelf::FlexStart);
        around.grid_container.justify_items = GridAlignment::Standard(AlignSelf::Center);
        let mut boxes = vec![[0., 0., 320., edge], [(160. - edge) / 2., 0., edge, edge]];
        boxes.extend(kids.iter().map(|_| [0., 0., 48., 20.]));
        assert_boxes(node(around, vec![tile_around(kids)]), &boxes);
    }
}

/// What takes a width from the height of a tile widens its column, and the tile with it. Firefox
/// leaves the columns as they are.
#[test]
fn a_width_that_follows_the_height_of_a_tile_widens_its_column() {
    let whole = LengthValue::Percent(1.);
    let ratio = |mut s: BoxStyle, width: f32| {
        s.aspect_ratio = Some(AspectRatio::new(width, 1.));
        s
    };
    let of_both = node(ratio(sized(whole, whole), 2.), vec![given(9., 9.)]);
    let of_the_height = node(
        ratio(sized(LengthValue::Auto, whole), 2.),
        vec![given(9., 9.)],
    );
    let mut row = flex(FlexDirection::Row);
    row.size = [whole; 2];
    let in_a_row = node(row, vec![node(ratio(style(Display::Block), 3.), vec![])]);
    let natural = || {
        let mut natural = part(1., 1.);
        natural.0.size[0] = LengthValue::Auto;
        natural
    };
    let small = [0., 0., 9., 9.];
    let kinds = [
        (of_both, 200., vec![[0., 0., 200., 200.], small]),
        (of_the_height, 200., vec![[0., 0., 400., 200.], small]),
        (
            in_a_row,
            300.,
            vec![[0., 0., 300., 300.], [0., 0., 900., 300.]],
        ),
        (natural(), 200., vec![[0., 0., 400., 200.]]),
    ]
    .map(|(kid, edge, inside)| (tile_around(vec![kid]), edge, inside));
    // A column stretches the image.
    let in_flex = [(FlexDirection::Row, 400.), (FlexDirection::Column, 200.)];
    let in_flex = in_flex.map(|(direction, width)| {
        let mut tile = flex(direction);
        tile.aspect_ratio = Some(AspectRatio::new(1., 1.));
        let image = [0., 0., width, 200.];
        (node(tile, vec![natural()]), 200., vec![image])
    });
    for (tile, edge, inside) in kinds.into_iter().chain(in_flex) {
        let mut around = grid(3, 0.);
        around.size[0] = px(300.);
        let tiles = vec![tile, tile_around(vec![]), tile_around(vec![])];
        let mut boxes = vec![[0., 0., 300., 100.], [0., 0., edge, edge]];
        boxes.extend(inside);
        boxes.extend([[edge, 0., 100., 100.], [edge + 100., 0., 100., 100.]]);
        assert_boxes(node(around, tiles), &boxes);
    }
}

/// The width of a box around an image of percentages is the natural one while no height is known,
/// and follows from the height once a row or the box itself gives one.
#[test]
fn a_box_around_an_image_of_percentages_follows_a_known_height() {
    let kinds = [
        (None, None, 40., 20.),
        (Some(50.), None, 100., 50.),
        (None, Some(50.), 100., 50.),
    ];
    for (row_height, own_height, width, height) in kinds {
        for nested in [false, true] {
            let mut row = flex(FlexDirection::Row);
            row.size[1] = row_height.map_or(LengthValue::Auto, px);
            let mut around = style(Display::Block);
            around.size[1] = own_height.map_or(LengthValue::Auto, px);
            let mut boxes = vec![[0., 0., 320., height], [0., 0., width, height]];
            let mut kids = vec![part(1., 1.)];
            if nested {
                // The block between has no height of its own, and so the image none to follow.
                kids = vec![node(style(Display::Block), kids)];
                boxes[1][2] = 40.;
                boxes.push([0., 0., 40., 20.]);
                boxes.push([0., 0., 40., 20.]);
            } else {
                boxes.push([0., 0., width, height]);
            }
            assert_boxes(node(row, vec![node(around, kids)]), &boxes);
        }
    }
}

/// So it is for a percentage in a `calc()`, here `calc(10% + 6px)`.
#[test]
fn a_box_around_an_image_of_a_calculated_height_follows_a_known_height() {
    let [height, _] = calculations(&mut CalcTable::default());
    let image = || {
        let mut image = part(1., 1.);
        image.0.size[1] = height;
        image
    };
    // The height of the row, its own or that of a box beside, and the width and height of the image.
    let kinds = [
        (Some(50.), 0., 22., 11.),
        (None, 0., 40., 8.),
        (None, 60., 40., 12.),
    ];
    for (row_height, beside, w, h) in kinds {
        let mut row = flex(FlexDirection::Row);
        row.size[1] = row_height.map_or(LengthValue::Auto, px);
        let items = vec![
            node(style(Display::Block), vec![image()]),
            given(30., beside),
        ];
        let height = row_height.unwrap_or(f32::max(beside, 20.));
        let boxes = [
            [0., 0., 320., height],
            [0., 0., w, height],
            [0., 0., w, h],
            [w, 0., 30., beside],
        ];
        assert_boxes(node(row, items), &boxes);
    }
    let edge = SHARE;
    assert_tiles(
        tile_around(vec![image()]),
        edge,
        &[[0., 0., edge, 1058. / 64.]],
    );
}

/// A box with a ratio as wide as its content: centred in a column, with `fit-content` in a block, and
/// in an automatic column. What gives it a height gives it a width too. Firefox has no `stretch`, and
/// in the grid it leaves the padding out of the ratio and the percentage out of the second column.
#[test]
fn a_height_of_a_fitted_box_gives_it_a_width() {
    let percent = LengthValue::Percent(0.5);
    let stretch = LengthValue::Keyword(SizeKeyword::Stretch);
    type Edit = fn(&mut BoxStyle);
    let padded: Edit = |s| (s.padding[0], s.padding[2]) = (px(10.), px(10.));
    let inside: Edit = |s| {
        (s.padding[0], s.padding[2]) = (px(10.), px(10.));
        s.box_sizing = BoxSizing::BorderBox;
    };
    let sizes: [(LengthValue, Edit, [[f32; 2]; 3]); 9] = [
        (LengthValue::Auto, |_| {}, [[48., 24.]; 3]),
        (px(40.), |_| {}, [[80., 40.]; 3]),
        (
            LengthValue::Auto,
            |s| s.min_size[1] = px(60.),
            [[120., 60.]; 3],
        ),
        (
            LengthValue::Auto,
            |s| s.max_size[1] = px(30.),
            [[48., 24.]; 3],
        ),
        (percent, |_| {}, [[100., 50.], [100., 50.], [48., 12.]]),
        (LengthValue::Auto, padded, [[48., 44.]; 3]),
        (
            LengthValue::Auto,
            inside,
            [[80., 40.], [48., 40.], [80., 40.]],
        ),
        (stretch, |_| {}, [[200., 100.], [200., 100.], [48., 24.]]),
        (
            LengthValue::Auto,
            |s| s.flex_grow = 1.,
            [[200., 100.], [48., 24.], [48., 24.]],
        ),
    ];
    for (height, edit, sizes) in sizes {
        let fitted = |width| {
            let mut s = sized(width, height);
            s.aspect_ratio = Some(AspectRatio::new(2., 1.));
            edit(&mut s);
            node(s, vec![given(48., 20.)])
        };
        let mut content = [0., 0., 48., 20.];
        let automatic = fitted(LengthValue::Auto);
        if automatic.0.padding[0] == px(10.) {
            content[1] = 10.;
        }
        let whole = [0., 0., 320., 100.];
        let [[w, h], [fit_w, fit_h], [grid_w, grid_h]] = sizes;
        let mut column = flex(FlexDirection::Column);
        (column.align_items, column.size[1]) = (AlignItems::Center, px(100.));
        let boxes = [whole, [(320. - w) / 2., 0., w, h], content];
        assert_boxes(node(column, vec![automatic]), &boxes);
        let mut block = style(Display::Block);
        block.size[1] = px(100.);
        let fit = fitted(LengthValue::Keyword(SizeKeyword::FitContent));
        let boxes = [whole, [0., 0., fit_w, fit_h], content];
        assert_boxes(node(block, vec![fit]), &boxes);
        let mut columns = style(Display::Grid);
        columns.grid.columns = vec![GridTrackSize::Auto; 2];
        columns.justify_content = JustifyContent::FlexStart;
        let items = vec![fitted(LengthValue::Auto), given(30., 10.)];
        let row = f32::max(grid_h, if height == percent { 24. } else { 0. });
        let boxes = [
            [0., 0., 320., row],
            [0., 0., grid_w, grid_h],
            content,
            [grid_w, 0., 30., 10.],
        ];
        assert_boxes(node(columns, items), &boxes);
    }
}

/// A box as wide as its content around a box with a ratio: `fit-content` in a block, an item of a row
/// and an absolute box. Both are as wide as the height of the inner one makes it.
#[test]
fn a_height_of_a_box_with_a_ratio_widens_the_box_around_it() {
    type Edit = fn(&mut BoxStyle);
    let forms: [(Edit, [f32; 2], f32); 7] = [
        (|_| {}, [48., 24.], 0.),
        (|s| s.size[1] = px(40.), [80., 40.], 0.),
        (|s| s.min_size[1] = px(60.), [120., 60.], 0.),
        (|s| s.max_size[1] = px(30.), [48., 24.], 0.),
        (|s| s.size[1] = LengthValue::Percent(0.5), [48., 24.], 0.),
        (
            |s| (s.padding[0], s.padding[2]) = (px(10.), px(10.)),
            [48., 44.],
            10.,
        ),
        (
            |s| {
                (s.padding[0], s.padding[2]) = (px(10.), px(10.));
                s.box_sizing = BoxSizing::BorderBox;
            },
            [48., 40.],
            10.,
        ),
    ];
    for (edit, [w, h], y) in forms {
        let mut inner = style(Display::Block);
        inner.aspect_ratio = Some(AspectRatio::new(2., 1.));
        edit(&mut inner);
        let percent = inner.size[1].is_percentage();
        let around = |s: BoxStyle| node(s, vec![node(inner.clone(), vec![given(48., 20.)])]);
        let boxes = |x: f32| [[x, 0., w, h], [0., 0., w, h], [0., y, 48., 20.]];

        let mut page = style(Display::Block);
        page.size[1] = px(100.);
        let whole = [0., 0., 320., 100.];
        let fit = sized(
            LengthValue::Keyword(SizeKeyword::FitContent),
            LengthValue::Auto,
        );
        let [a, b, c] = boxes(0.);
        assert_boxes(node(page.clone(), vec![around(fit)]), &[whole, a, b, c]);

        let mut badge = style(Display::Block);
        badge.position = Position::Absolute;
        (badge.inset[0], badge.inset[1]) = (px(0.), px(0.));
        page.position = Position::Relative;
        let [a, b, c] = boxes(320. - w);
        assert_boxes(node(page, vec![around(badge)]), &[whole, a, b, c]);

        // The row stretches the item, which makes its height definite.
        let [a, mut b, c] = boxes(0.);
        if percent {
            b[3] = h / 2.;
        }
        let items = vec![around(style(Display::Block)), given(30., 10.)];
        let row = [[0., 0., 320., h], a, b, c, [w, 0., 30., 10.]];
        assert_boxes(node(flex(FlexDirection::Row), items), &row);
    }
}

/// The height of a row makes an item with a ratio 40px wide. Its content makes it wider.
#[test]
fn content_widens_an_item_that_a_row_gives_a_height() {
    let content = [0., 0., 50., 20.];
    let plain = (vec![given(50., 20.)], vec![content]);
    let between = node(style(Display::Block), vec![given(50., 20.)]);
    let nested = (vec![between], vec![content; 2]);
    let mut inner = flex(FlexDirection::Row);
    inner.size[0] = LengthValue::Percent(1.);
    let inner = node(inner, vec![given(40., 20.), given(10., 64.)]);
    let boxes = vec![[0., 0., 50., 64.], [0., 0., 40., 20.], [40., 0., 10., 64.]];
    for (kids, inside) in [plain, nested, (vec![inner], boxes)] {
        let mut row = flex(FlexDirection::Row);
        row.size[1] = px(40.);
        let mut item = style(Display::Block);
        item.aspect_ratio = Some(AspectRatio::new(1., 1.));
        let mut boxes = vec![[0., 0., 320., 40.], [0., 0., 50., 40.]];
        boxes.extend(inside);
        boxes.push([50., 0., 30., 10.]);
        assert_boxes(node(row, vec![node(item, kids), given(30., 10.)]), &boxes);
    }
}

/// Padding that the ratio takes in can be higher than the ratio makes the box. It widens the box
/// around, in Chromium; in Firefox only the box itself.
#[test]
fn padding_higher_than_a_box_with_a_ratio_widens_the_box_around_it() {
    let mut inner = style(Display::Block);
    inner.aspect_ratio = Some(AspectRatio::new(2., 1.));
    inner.box_sizing = BoxSizing::BorderBox;
    (inner.padding[0], inner.padding[2]) = (px(60.), px(60.));
    let inner = || node(inner.clone(), vec![given(48., 20.)]);
    let widened = [[0., 0., 240., 140.], [0., 60., 48., 20.]];
    let items = vec![node(style(Display::Block), vec![inner()]), given(30., 10.)];
    let whole = [0., 0., 320., 140.];
    assert_boxes(
        node(flex(FlexDirection::Row), items),
        &[
            whole,
            widened[0],
            widened[0],
            widened[1],
            [240., 0., 30., 10.],
        ],
    );
    let fit = sized(
        LengthValue::Keyword(SizeKeyword::FitContent),
        LengthValue::Auto,
    );
    assert_boxes(
        node(style(Display::Block), vec![node(fit, vec![inner()])]),
        &[whole, widened[0], widened[0], widened[1]],
    );
}

/// The item of a row of a known height is as wide as the box with a ratio in it, which reads that
/// height in its own. In Firefox `stretch` is unknown, and the item around the wide content at half of
/// the height is 100px wide.
#[test]
fn a_box_with_a_ratio_reads_the_height_of_the_row_around_its_parent() {
    let percent = LengthValue::Percent;
    let stretch = LengthValue::Keyword(SizeKeyword::Stretch);
    let auto = LengthValue::Auto;
    // The height and its limits, and the size around 48 by 20px and around 150 by 10px.
    let forms = [
        ([auto, auto, auto], [[48., 24.], [150., 75.]]),
        ([stretch, auto, auto], [[200., 100.]; 2]),
        ([auto, stretch, auto], [[200., 100.]; 2]),
        ([auto, auto, stretch], [[48., 24.], [150., 75.]]),
        ([percent(0.5), auto, auto], [[100., 50.], [150., 50.]]),
        ([auto, percent(0.5), auto], [[100., 50.], [150., 75.]]),
        ([auto, auto, percent(0.1)], [[20., 10.]; 2]),
    ];
    let displays = [
        style(Display::Block),
        flex(FlexDirection::Row),
        flex(FlexDirection::Column),
    ];
    for (display, ([height, least, most], sizes)) in
        displays.iter().flat_map(|d| forms.map(|form| (d, form)))
    {
        for ([content_w, content_h], [w, h]) in [[48., 20.], [150., 10.]].into_iter().zip(sizes) {
            let mut inner = display.clone();
            inner.size[1] = height;
            (inner.min_size[1], inner.max_size[1]) = (least, most);
            inner.aspect_ratio = Some(AspectRatio::new(2., 1.));
            let inner = node(inner, vec![given(content_w, content_h)]);
            let mut row = flex(FlexDirection::Row);
            row.size[1] = px(100.);
            let items = vec![node(style(Display::Block), vec![inner]), given(30., 10.)];
            // An item shrinks into a lower container.
            let is_flex = display.display == Display::Flex;
            let content = match display.flex_direction {
                FlexDirection::Row if is_flex => [content_w.min(w), content_h],
                FlexDirection::Column if is_flex => [content_w, content_h.min(h)],
                _ => [content_w, content_h],
            };
            assert_boxes(
                node(row, items),
                &[
                    [0., 0., 320., 100.],
                    [0., 0., w, 100.],
                    [0., 0., w, h],
                    [0., 0., content[0], content[1]],
                    [w, 0., 30., 10.],
                ],
            );
        }
    }
}

/// A flex container as a tile, of automatic width, with its items in the middle.
fn flex_tile(direction: FlexDirection, edit: impl Fn(&mut BoxStyle)) -> BoxStyle {
    let mut tile = flex(direction);
    tile.aspect_ratio = Some(AspectRatio::new(1., 1.));
    (tile.justify_content, tile.align_items) = (JustifyContent::Center, AlignItems::Center);
    edit(&mut tile);
    tile
}

/// Firefox leaves the columns as they are where the content of a tile widens it.
#[test]
fn a_flex_container_is_a_tile_as_wide_as_its_column() {
    use FlexDirection::{Column, Row};
    let (third, sixth) = (1835. / 64., 2731. / 64.);
    for direction in [Row, Column] {
        let tile = |kids| node(flex_tile(direction, |_| {}), kids);
        assert_tiles(
            tile(vec![given(48., 20.)]),
            SHARE,
            &[[third, sixth, 48., 20.]],
        );
        // An image fills it, or half of it, and widens it with a minimum.
        assert_tiles(tile(vec![part(1., 1.)]), SHARE, &[[0., 0., SHARE, SHARE]]);
        let half = [1685. / 64., 1685. / 64., SHARE / 2., SHARE / 2.];
        assert_tiles(tile(vec![part(0.5, 0.5)]), SHARE, &[half]);
        let mut least = part(1., 1.);
        least.0.min_size[0] = px(130.);
        assert_tiles(tile(vec![least]), 130., &[[0., 0., 130., 130.]]);
        assert_tiles(tile(vec![given(20., 130.)]), 130., &[[55., 0., 20., 130.]]);
        assert_tiles(tile(vec![given(150., 20.)]), 150., &[[0., 65., 150., 20.]]);
    }
    // A wrapping column has the room of its height for the second item.
    for direction in [Row, Column] {
        let wrapping = flex_tile(direction, |s| {
            s.flex_wrap = FlexWrap::Wrap;
            (s.justify_content, s.align_items) = (JustifyContent::FlexStart, AlignItems::FlexStart);
        });
        let second = match direction {
            Row => [30., 0., 40., 10.],
            _ => [0., 20., 40., 10.],
        };
        let kids = vec![given(30., 20.), given(40., 10.)];
        let inside = [[0., 0., 30., 20.], second];
        assert_tiles(node(wrapping, kids), SHARE, &inside);
    }
}

/// What gives a flex container a height gives it the width of its ratio, and a box around it too.
#[test]
fn a_height_of_a_flex_tile_gives_it_a_width() {
    type Edit = fn(&mut BoxStyle);
    let forms: [(Edit, [f32; 2], [f32; 2]); 4] = [
        (|_| {}, [48., 48.], [0., 14.]),
        (|s| s.size[1] = px(70.), [70., 70.], [11., 25.]),
        (|s| s.min_size[1] = px(50.), [50., 50.], [1., 15.]),
        (
            |s| {
                (s.padding[0], s.padding[2]) = (px(60.), px(60.));
                s.box_sizing = BoxSizing::BorderBox;
            },
            [120., 140.],
            [36., 60.],
        ),
    ];
    for (edit, [w, h], [x, y]) in forms {
        let fit = sized(
            LengthValue::Keyword(SizeKeyword::FitContent),
            LengthValue::Auto,
        );
        let tile = node(flex_tile(FlexDirection::Row, edit), vec![given(48., 20.)]);
        let page = node(style(Display::Block), vec![node(fit, vec![tile])]);
        let whole = [0., 0., w, h];
        assert_boxes(page, &[[0., 0., 320., h], whole, whole, [x, y, 48., 20.]]);
    }
}

/// A width of `min-content` as a limit holds what the edges above and below give through the ratio.
/// Firefox leaves that out.
#[test]
fn a_keyword_limit_counts_the_edges_that_the_ratio_takes_in() {
    type Edit = fn(&mut BoxStyle);
    let keyword = LengthValue::Keyword(SizeKeyword::MinContent);
    // The edges, the size when empty, and the size and the place of the content around a box.
    let forms: [(Edit, f32, [f32; 2], [f32; 2]); 4] = [
        (|s| s.border.top = units(3), 3., [20., 20.], [0., 3.]),
        (|s| s.padding[0] = px(30.), 30., [30., 40.], [0., 30.]),
        (
            |s| s.padding[2] = LengthValue::Percent(0.1),
            32.,
            [32., 42.],
            [0., 0.],
        ),
        (|s| s.padding = [px(8.); 4], 16., [36., 36.], [8., 8.]),
    ];
    for (edit, empty, [w, h], [x, y]) in forms {
        for display in [Display::Block, Display::Flex] {
            for least in [false, true] {
                let mut s = style(display);
                (s.aspect_ratio, s.box_sizing) =
                    (Some(AspectRatio::new(1., 1.)), BoxSizing::BorderBox);
                if least {
                    (s.size[0], s.min_size[0]) = (px(0.), keyword);
                } else {
                    s.max_size[0] = keyword;
                }
                edit(&mut s);
                let page = |kids| node(style(Display::Block), vec![node(s.clone(), kids)]);
                let whole = [[0., 0., 320., empty], [0., 0., empty, empty]];
                assert_boxes(page(vec![]), &whole);
                let boxes = [[0., 0., 320., h], [0., 0., w, h], [x, y, 20., 10.]];
                assert_boxes(page(vec![given(20., 10.)]), &boxes);
            }
        }
    }
}

/// A block and a flex container as a tile of automatic width.
fn tiles() -> [BoxStyle; 2] {
    [fitting_tile(), flex_tile(FlexDirection::Row, |_| {})]
}

/// Tiles of automatic width cost what boxes of a given height cost around the same content.
#[test]
fn tiles_of_automatic_width_are_laid_out_once() {
    let contents: [fn() -> Node; 2] = [|| given(20., 20.), || part(1., 1.)];
    for (content, tile) in contents.iter().flat_map(|c| tiles().map(|tile| (c, tile))) {
        for width in [320., 320.1] {
            let work = |item: BoxStyle| {
                let mut around = style(Display::Block);
                around.size[0] = px(width);
                let tiles = (0..24).map(|_| node(item.clone(), vec![content()]));
                let page = node(around, vec![node(grid(3, 2.), tiles.collect())]);
                solve_and_charge(&page, u32::MAX).1
            };
            let mut of_height = tile.clone();
            (of_height.aspect_ratio, of_height.size[1]) = (None, px(105.));
            let (tiles, boxes) = (work(tile.clone()), work(of_height));
            assert!(tiles <= boxes + 24, "{tiles} instead of {boxes}");
        }
    }
}

#[test]
fn edits_and_resizes_of_tiles_with_content_give_a_fresh_layout() {
    let contents: [fn() -> Node; 2] = [|| given(20., 20.), || part(1., 1.)];
    for (content, around) in contents.iter().flat_map(|c| tiles().map(|tile| (c, tile))) {
        let page = || {
            let tiles = (0..6).map(|_| node(around.clone(), vec![content()]));
            node(
                style(Display::Block),
                vec![node(grid(3, 2.), tiles.collect())],
            )
        };
        for edited in [
            sized(px(20.), px(130.)),
            sized(px(150.), px(20.)),
            of_height(9.),
        ] {
            if content().1 == Source::None {
                assert_edit(page(), &[0, 1, 0], edited);
            }
        }
        for edited in [tile(1., 1.), of_height(20.), tile(4., 3.)] {
            assert_edit(page(), &[0, 1], edited);
        }
        for width in [200., 267., 390.] {
            assert_edit(page(), &[], sized(px(width), LengthValue::Auto));
        }
    }
}

/// A tile of automatic width with a padding (top, right, bottom, left) and a border.
fn edged(sizing: BoxSizing, padding: [LengthValue; 4], border: i32) -> BoxStyle {
    let border = units(border);
    BoxStyle {
        box_sizing: sizing,
        padding,
        border: LayoutSides {
            top: border,
            right: border,
            bottom: border,
            left: border,
        },
        ..fitting_tile()
    }
}

/// The boxes are also Firefox's.
#[test]
fn a_tile_is_a_square_of_its_column_with_its_padding_and_border() {
    let part_of_column = (SHARE * 64. * 0.05).floor() / 64.;
    for (sizing, [down, across], border, inset) in [
        (BoxSizing::BorderBox, [px(8.); 2], 0, [8., 8.]),
        (BoxSizing::BorderBox, [px(8.); 2], 1, [9., 9.]),
        (BoxSizing::BorderBox, [px(16.), px(12.)], 0, [16., 12.]),
        (
            BoxSizing::BorderBox,
            [LengthValue::Percent(0.05); 2],
            0,
            [part_of_column; 2],
        ),
        (BoxSizing::ContentBox, [px(8.); 2], 0, [8., 8.]),
    ] {
        let tile = edged(sizing, [down, across, down, across], border);
        let [top, left] = inset;
        let inside = [left, top, SHARE - 2. * left, SHARE - 2. * top];
        assert_tiles(node(tile, vec![part(1., 1.)]), SHARE, &[inside]);
    }
}

/// The ratio is that of the content, so a padding that is not the same in both directions makes the
/// tile no square. A width of 100% makes it wider than its column.
#[test]
fn a_tile_whose_ratio_is_that_of_its_content_can_leave_its_column() {
    let page = |padding: [f32; 2], width, last: &[[f32; 4]]| {
        let [down, across] = padding.map(px);
        let mut edged = edged(BoxSizing::ContentBox, [down, across, down, across], 0);
        edged.size[0] = width;
        let tiles = vec![
            node(edged, vec![part(1., 1.)]),
            tile_around(vec![]),
            tile_around(vec![]),
        ];
        assert_boxes(node(grid(3, 2.), tiles), last);
    };
    let inside = 5206. / 64.;
    page(
        [12., 16.],
        LengthValue::Auto,
        &[
            [0., 0., 320., SHARE],
            [0., 0., SHARE + 8., SHARE],
            [16., 12., inside, inside],
            [SHARE + 10., 0., SHARE, SHARE],
            [2. * SHARE + 12., 0., SHARE, SHARE],
        ],
    );
    let share = 7765. / 64.;
    page(
        [8., 8.],
        LengthValue::Percent(1.),
        &[
            [0., 0., 320., share],
            [0., 0., share + 16., share + 16.],
            [8., 8., share, share],
            [share + 2., 0., share, share],
            [2. * share + 4., 0., share, share],
        ],
    );
}

/// As above, where nothing in the tiles takes up their width.
#[test]
fn empty_tiles_whose_content_is_as_wide_as_their_column_overlap() {
    let mut wide = edged(BoxSizing::ContentBox, [px(8.); 4], 0);
    wide.size[0] = LengthValue::Percent(1.);
    let [share, edge] = [7766. / 64., 8790. / 64.];
    let square = |i: f32| [i * (share + 128. / 64.), 0., edge, edge];
    assert_boxes(
        node(grid(3, 2.), empty(vec![wide; 3])),
        &[[0., 0., 320., share], square(0.), square(1.), square(2.)],
    );
}

/// A padding that is the same in both directions only without its percentage makes no square either.
#[test]
fn a_percentage_in_the_padding_of_a_tile_counts() {
    let padding = [px(6.), px(12.), px(6.), LengthValue::Percent(0.05)];
    let low = edged(BoxSizing::ContentBox, padding, 0);
    let tile = |x: f32, width: f32, height: f32| [x, 0., width, height].map(|v| v / 64.);
    assert_boxes(
        node(grid(3, 2.), empty(vec![low; 3])),
        &[
            tile(0., 20480., 6405.),
            tile(0., 6741., 6404.),
            tile(6869., 6741., 6404.),
            tile(13738., 6742., 6405.),
        ],
    );
}

/// An empty tile is at least as high as its padding, and so as wide.
#[test]
fn the_padding_of_an_empty_tile_widens_its_column() {
    let high = edged(BoxSizing::BorderBox, [px(120.), px(0.), px(0.), px(0.)], 0);
    let square = |i: f32| [i * 122., 0., 120., 120.];
    assert_boxes(
        node(grid(3, 2.), empty(vec![high; 3])),
        &[[0., 0., 320., 120.], square(0.), square(1.), square(2.)],
    );
}

/// Columns that start at nothing are as wide as the padding of the tiles and the text in them.
#[test]
fn the_padding_of_squares_is_part_of_the_width_of_their_grid() {
    for (padding, without, around_text) in [([8., 8.], 16., 216.), ([60., 0.], 120., 200.)] {
        let [down, across] = padding.map(px);
        let tile = edged(BoxSizing::BorderBox, [down, across, down, across], 0);
        for (tile, edge) in [
            (node(tile.clone(), vec![]), without),
            (text(tile), around_text),
        ] {
            let mut boxes = around_tiles(3. * edge, edge);
            boxes.extend([0., 1., 2.].map(|i| [i * edge, 0., edge, edge]));
            let tiles = (0..3).map(|_| Node(tile.0.clone(), tile.1, vec![]));
            assert_boxes(board(3, 0., tiles.collect()), &boxes);
        }
    }
}
