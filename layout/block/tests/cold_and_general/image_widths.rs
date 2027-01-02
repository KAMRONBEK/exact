//! Containers as wide as an image and a box beside it. The boxes are Chromium's.
use super::implicit_column::assert_cold_with_flex;
use super::unread_ratios::host_image;
use super::*;

/// The image, 40 by 20 by nature, and a box of 50 by 10 in the container, which is as wide as
/// the two where a column of the width does not stretch it.
fn fitted(width: f32, direction: FlexDirection, image: &BoxStyle) -> Node {
    let mut container = style(Display::Flex);
    container.flex_direction = direction;
    let mut beside = style(Display::Block);
    beside.size = [px(50.), px(10.)];
    beside.flex_shrink = 0.;
    let content = node(
        container,
        vec![host_image(image.clone()), node(beside, vec![])],
    );
    let mut around = style(Display::Flex);
    around.flex_direction = FlexDirection::Column;
    around.align_items = AlignItems::FlexStart;
    around.size[0] = px(width);
    node(around, vec![content])
}

#[test]
fn a_container_is_as_wide_as_the_image_in_it() {
    let [row, column] = [FlexDirection::Row, FlexDirection::Column];
    let all = LengthValue::Percent(1.);
    fn narrowest() -> LengthValue {
        LengthValue::Keyword(SizeKeyword::MinContent)
    }
    type Shape = (FlexDirection, fn(&mut BoxStyle), [[f32; 3]; 2]);
    // The widths of the container, then the width and the height of the image, in a column of
    // no width and in one of 320.
    let shapes: [Shape; 18] = [
        (row, |s| s.size[0] = px(80.), [[130., 80., 40.]; 2]),
        (
            row,
            |s| (s.size[0], s.max_size[0]) = (px(80.), px(60.)),
            [[110., 60., 30.]; 2],
        ),
        (
            row,
            |s| (s.size, s.min_size[0]) = ([px(20.); 2], px(44.)),
            [[94., 44., 20.]; 2],
        ),
        (row, |s| s.size[1] = px(10.), [[70., 20., 10.]; 2]),
        (
            row,
            |s| {
                s.box_sizing = BoxSizing::BorderBox;
                (s.size[1], s.padding[0], s.padding[3]) = (px(10.), px(4.), px(6.));
            },
            [[68., 18., 10.]; 2],
        ),
        (row, |_| {}, [[90., 40., 20.]; 2]),
        (row, |s| s.max_size[0] = px(30.), [[80., 30., 15.]; 2]),
        (column, |s| s.size[1] = px(10.), [[50., 50., 10.]; 2]),
        (column, |_| {}, [[50., 50., 25.]; 2]),
        // A basis is a height here.
        (
            column,
            |s| {
                (s.size[1], s.flex_basis) = (px(30.), px(5.));
                s.align_self = AlignSelf::Center;
            },
            [[60., 40., 20.]; 2],
        ),
        // Beside a percentage, a keyword still means the width of the image.
        (
            row,
            |s| (s.size[0], s.max_size[0]) = (LengthValue::Percent(0.5), narrowest()),
            [[50., 25., 12.5], [90., 40., 20.]],
        ),
        (
            row,
            |s| (s.size[0], s.min_size[0]) = (LengthValue::Percent(0.5), narrowest()),
            [[90., 40., 20.]; 2],
        ),
        (
            row,
            |s| {
                (s.size[0], s.max_size[0]) = (LengthValue::Percent(0.5), narrowest());
                s.flex_shrink = 0.;
            },
            [[50., 25., 12.5], [90., 40., 20.]],
        ),
        // A percentage lets the image shrink to its minimum (CSS Sizing 3 §5.2.2), but not one
        // that keeps its flex base size.
        (
            row,
            |s| (s.size[0], s.min_size[0]) = (px(80.), px(30.)),
            [[80., 30., 15.], [130., 80., 40.]],
        ),
        (
            row,
            |s| (s.size[0], s.flex_shrink) = (px(80.), 0.),
            [[130., 80., 40.]; 2],
        ),
        // Without a width to refer to, a percentage basis is the content, and not the width.
        (
            row,
            |s| {
                (s.size[0], s.flex_shrink) = (px(80.), 0.);
                s.flex_basis = LengthValue::Percent(0.1);
            },
            [[50., 40., 20.], [130., 40., 20.]],
        ),
        (
            row,
            |s| {
                (s.size[0], s.min_size[0], s.flex_shrink) = (px(80.), px(30.), 0.);
                s.flex_basis = LengthValue::Percent(0.1);
            },
            [[80., 30., 15.], [130., 30., 15.]],
        ),
        (
            column,
            |s| s.size[0] = px(80.),
            [[50., 50., 25.], [80., 80., 40.]],
        ),
    ];
    for (which, (direction, edit, expected)) in shapes.into_iter().enumerate() {
        let mut image = style(Display::Block);
        if direction == row {
            image.align_self = AlignSelf::FlexStart;
        }
        edit(&mut image);
        if which >= 13 {
            image.max_size[0] = all;
        }
        for (width, expected) in [0., 320.].into_iter().zip(expected) {
            let root = fitted(width, direction, &image);
            for layout in LAYOUTS {
                let boxes = boxes(&layout(&root));
                let [_, _, w, h] = boxes[2];
                assert_eq!([boxes[1][2], w, h], expected, "{which} in {width}");
            }
            // The fast path leaves the layout of these images with a flex basis or a keyword.
            let keyword = [image.min_size[0], image.max_size[0]].contains(&narrowest());
            if image.flex_basis == LengthValue::Auto && !keyword {
                assert_cold_with_flex(&root);
            }
        }
    }
}

/// A box of a given width in a row has that width whatever the image in it asks for, and the fast
/// path does not ask. A flex basis below the width is raised to what the content needs, which is
/// nothing for an image of a percentage width (CSS Sizing 3 §5.2.2). The boxes are Chromium's;
/// Firefox's have another width only for the row in that last case, 112.
#[test]
fn a_box_of_a_given_width_does_not_follow_the_image_in_it() {
    let [auto, all] = [LengthValue::Auto, LengthValue::Percent(1.)];
    // The sizes of the box, its flex basis and the sizes of the image, then the width of the row
    // and the sizes of the box and the image.
    let shapes = [
        ([px(62.); 2], auto, [all; 2], [112., 62., 62., 62., 62.]),
        ([px(62.), auto], auto, [all; 2], [112., 62., 31., 62., 31.]),
        ([px(62.); 2], auto, [auto, all], [112., 62., 62., 124., 62.]),
        ([px(62.); 2], px(10.), [all; 2], [60., 10., 62., 10., 62.]),
        (
            [px(62.); 2],
            px(10.),
            [auto, all],
            [112., 62., 62., 124., 62.],
        ),
    ];
    for display in [Display::Flex, Display::Block, Display::Grid] {
        for (size, basis, image_size, expected) in &shapes {
            for width in [0., 320.] {
                let mut image = style(Display::Block);
                image.size = image_size.clone();
                let mut sized = style(display);
                (sized.size, sized.flex_basis) = (size.clone(), basis.clone());
                let mut root = fitted(width, FlexDirection::Row, &image);
                let row = &mut root.2[0];
                row.0.align_items = AlignItems::FlexStart;
                row.2[0] = node(sized, vec![host_image(image)]);
                let case = format!("{display:?} {size:?} {basis:?} {image_size:?} in {width}");
                for layout in LAYOUTS {
                    let boxes = boxes(&layout(&root));
                    let [[_, _, w, h], [_, _, image_w, image_h]] = [boxes[2], boxes[3]];
                    assert_eq!([boxes[1][2], w, h, image_w, image_h], *expected, "{case}");
                }
                // Under a flex basis, the fast path leaves the row to the general one.
                if display == Display::Block && *basis == auto {
                    assert_cold_with_flex(&root);
                }
            }
        }
    }
}

/// An image whose height is a percentage of the height that the style of a flex container gives has
/// the width of that height and its ratio, and so does a container as wide as its content. The
/// boxes are Chromium's and Firefox's.
#[test]
fn a_container_is_as_wide_as_an_image_of_its_height() {
    const ALL: LengthValue = LengthValue::Percent(1.);
    type Edit = fn(&mut BoxStyle);
    // Each with its size in a container with room that is so high inside, and whether it has no
    // width in one without room.
    let images: [(Edit, fn(f32) -> [f32; 2], bool); 6] = [
        (|s| s.size[1] = ALL, |h| [2. * h, h], false),
        (
            |s| s.size[1] = LengthValue::Percent(0.5),
            |h| [h, h / 2.],
            false,
        ),
        (|s| s.size = [ALL; 2], |h| [2. * h, h], true),
        (
            |s| (s.size[1], s.max_size[0]) = (ALL, ALL),
            |h| [2. * h, h],
            true,
        ),
        (
            |s| {
                s.box_sizing = BoxSizing::BorderBox;
                s.size[1] = ALL;
                s.padding = [px(3.), px(5.), px(3.), px(5.)];
            },
            |h| [2. * h - 2., h],
            false,
        ),
        (
            |s| (s.size[1], s.min_size[0]) = (ALL, px(50.)),
            |h| [50_f32.max(2. * h), h],
            false,
        ),
    ];
    // The container is 28 high by its style. Then its height, and the height inside it.
    let containers: [(Edit, [f32; 2]); 6] = [
        (|_| {}, [28., 28.]),
        (
            |s| (s.padding[0], s.padding[2]) = (px(4.), px(4.)),
            [36., 28.],
        ),
        (
            |s| {
                s.box_sizing = BoxSizing::BorderBox;
                (s.padding[0], s.padding[2]) = (px(4.), px(4.));
            },
            [28., 20.],
        ),
        (|s| s.min_size[1] = px(40.), [40., 40.]),
        (|s| s.max_size[1] = px(10.), [10., 10.]),
        (|s| s.flex_basis = px(40.), [40., 40.]),
    ];
    let lines = [FlexDirection::Row, FlexDirection::Column];
    for (around, direction) in lines.into_iter().flat_map(|a| lines.map(|d| (a, d))) {
        for (at, (shape, [height, inside])) in containers.iter().enumerate() {
            // A flex basis is a height in a column only.
            if at == 5 && around == FlexDirection::Row {
                continue;
            }
            for (of, (edit, size, has_no_width)) in images.iter().enumerate() {
                for width in [0., 320.] {
                    let [mut wide, high] = size(*inside);
                    if *has_no_width && width == 0. {
                        wide = 0.;
                    }
                    let mut image = style(Display::Block);
                    edit(&mut image);
                    let mut root = fitted(width, direction, &image);
                    root.0.flex_direction = around;
                    let container = &mut root.2[0];
                    container.0.size[1] = px(28.);
                    shape(&mut container.0);
                    container.2.truncate(1);
                    for layout in LAYOUTS {
                        let boxes = boxes(&layout(&root));
                        let [[_, _, w, h], [_, _, image_w, image_h]] = [boxes[1], boxes[2]];
                        let case = format!("{direction:?} {at} in {around:?}, image {of}, {width}");
                        assert_eq!(
                            [w, h, image_w, image_h],
                            [wide, *height, wide, high],
                            "{case}"
                        );
                    }
                    // A column around the container can give it another height, and in a column the
                    // fast path leaves most of these images to the general one.
                    if [around, direction] == [FlexDirection::Row; 2] {
                        assert_cold_with_flex(&root);
                    }
                }
            }
        }
    }
}

/// Limits and padding in percent change the height that the style of the container gives by what is
/// around it. The boxes are Chromium's and Firefox's.
#[test]
fn an_image_of_its_containers_height_follows_percentages_in_it() {
    let [tenth, half, all] = [0.1, 0.5, 1.].map(LengthValue::Percent);
    let box_of = |edit: &dyn Fn(&mut BoxStyle), content| {
        let mut s = style(Display::Flex);
        edit(&mut s);
        node(s, vec![content])
    };
    let in_row = |container: &dyn Fn(&mut BoxStyle), in_column: bool| {
        let mut image = style(Display::Block);
        image.size[1] = all;
        let sized = |s: &mut BoxStyle| {
            s.size[1] = px(28.);
            container(s);
        };
        let mut content = box_of(&sized, host_image(image));
        if in_column {
            let column = |s: &mut BoxStyle| {
                (s.flex_direction, s.size[1]) = (FlexDirection::Column, all);
            };
            content = box_of(&column, content);
        }
        let root = box_of(&|s| s.size = [px(200.), px(40.)], content);
        let sizes = LAYOUTS.map(|layout| {
            let boxes = boxes(&layout(&root));
            [boxes.len() - 2, boxes.len() - 1].map(|of| [boxes[of][2], boxes[of][3]])
        });
        assert!(sizes.iter().all(|of| *of == sizes[0]), "{sizes:?}");
        sizes[0]
    };
    let limited = in_row(&|s| s.max_size[1] = half, true);
    assert_eq!(limited, [[40., 20.]; 2]);
    let raised = in_row(&|s| s.min_size[1] = all, true);
    assert_eq!(raised, [[80., 40.]; 2]);
    let padded = |s: &mut BoxStyle| {
        (s.box_sizing, s.padding[0]) = (BoxSizing::BorderBox, tenth);
    };
    assert_eq!(in_row(&padded, false), [[16., 28.], [16., 8.]]);
}

/// A column gives the container another height also where a `display: contents` box stands between
/// the two. The boxes are Chromium's and Firefox's.
#[test]
fn a_column_gives_a_height_through_a_contents_box() {
    let mut image = style(Display::Block);
    image.size[1] = LengthValue::Percent(1.);
    let mut container = style(Display::Flex);
    (container.flex_direction, container.size[1]) = (FlexDirection::Column, px(62.));
    let mut column = style(Display::Flex);
    column.flex_direction = FlexDirection::Column;
    (column.size[1], column.align_items) = (px(60.), AlignItems::Center);
    let container = node(container, vec![host_image(image)]);
    let contents = node(style(Display::Contents), vec![container]);
    let root = node(column, vec![contents]);
    for layout in LAYOUTS {
        let boxes = boxes(&layout(&root));
        assert_eq!([&boxes[1][2..], &boxes[2][2..]], [[120., 60.]; 2]);
    }
}

/// An image in block flow whose width is given takes its height from its style, or else from that
/// width after its limits. The fast path lays it out as an empty box of the size.
#[test]
fn an_image_in_flow_follows_the_width_of_its_style() {
    let auto = LengthValue::Auto;
    let none = [auto; 2];
    let [all, half] = [1., 0.5].map(LengthValue::Percent);
    // The sizes, minimums and maximums, then the size in a box that is 120 wide.
    let shapes = [
        ([px(80.), auto], none, none, [80., 40.]),
        ([half, auto], none, none, [60., 30.]),
        ([px(200.), auto], none, [all, auto], [120., 60.]),
        ([px(10.), auto], [half, auto], none, [60., 30.]),
        ([px(80.), auto], none, [auto, px(10.)], [80., 10.]),
        ([half, auto], [auto, px(50.)], none, [60., 50.]),
        ([px(80.), px(30.)], none, [half, auto], [60., 30.]),
        ([all, px(30.)], [auto, px(40.)], [px(70.), auto], [70., 40.]),
    ];
    for (size, min_size, max_size, expected) in shapes {
        let mut image = style(Display::Block);
        (image.size, image.min_size, image.max_size) = (size, min_size, max_size);
        let around = |child| {
            let mut around = style(Display::Block);
            around.size[0] = px(120.);
            let mut beside = style(Display::Block);
            beside.size = [px(50.), px(10.)];
            node(around, vec![child, node(beside, vec![])])
        };
        let mut sized = style(Display::Block);
        sized.size = expected.map(px);
        let [image, empty] = [host_image(image), node(sized, vec![])].map(around);
        for layout in LAYOUTS {
            assert_eq!(boxes(&layout(&image))[1][2..], expected, "{size:?}");
        }
        let charges = |root| solve_and_charge(root, u32::MAX).1;
        assert_eq!(charges(&image), charges(&empty), "declined {size:?}");
    }
}

/// An image in block flow fills a box of a known height by percentages of both sizes. Where that
/// height is not known, a percentage of it is `auto`, and the ratio gives the height: that of the
/// image, or the one of the style in its place, without the natural height as a minimum.
#[test]
fn an_image_in_flow_uses_its_ratio_where_its_height_is_open() {
    let auto = LengthValue::Auto;
    let none = [auto; 2];
    let [all, half] = [1., 0.5].map(LengthValue::Percent);
    // The sizes, minimums and maximums, then the size in a box of 120 by 90, but for an open height.
    let shapes = [
        ([all, all], none, none, (120., Some(90.))),
        ([half, all], [px(70.), all], none, (70., Some(90.))),
        ([px(50.), all], none, [all, half], (50., Some(45.))),
        ([all, px(30.)], none, none, (120., Some(30.))),
        ([all, auto], none, [half, auto], (60., None)),
        ([all, auto], none, [auto, px(20.)], (120., Some(20.))),
        ([half, all], [auto, px(95.)], none, (60., Some(95.))),
    ];
    fn authored(style: BoxStyle) -> Node {
        let mut image = host_image(style);
        image.0.aspect_ratio = Some(AspectRatio::new(4., 1.));
        image.0.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: false,
        };
        image
    }
    // The ratio of an image that has loaded goes before the one that its style gives for until then.
    fn replaced(style: BoxStyle) -> Node {
        let mut image = authored(style);
        image.0.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: true,
        };
        image
    }
    let images: [(fn(BoxStyle) -> Node, f32); 4] = [
        (host_image, 2.),
        (super::image, 2.),
        (authored, 4.),
        (replaced, 2.),
    ];
    for (size, min_size, max_size, (width, height)) in shapes {
        let limit = if min_size[1].is_auto() {
            max_size[1]
        } else {
            min_size[1]
        };
        let mut style_of = style(Display::Block);
        (style_of.size, style_of.min_size, style_of.max_size) = (size, min_size, max_size);
        for (image, ratio) in images {
            for known in [true, false] {
                let around = |child| {
                    let mut around = style(Display::Block);
                    around.size = [px(120.), if known { px(90.) } else { auto }];
                    node(style(Display::Block), vec![node(around, vec![child])])
                };
                let given = known || size[1] == px(30.) || [px(20.), px(95.)].contains(&limit);
                let expected = [width, height.filter(|_| given).unwrap_or(width / ratio)];
                let page = around(image(style_of.clone()));
                for layout in LAYOUTS {
                    let size_of = boxes(&layout(&page))[2];
                    assert_eq!(size_of[2..], expected, "{size:?} {ratio} {known}");
                }
                let mut sized = style(Display::Block);
                sized.size = expected.map(px);
                let charges = |root| solve_and_charge(root, u32::MAX).1;
                let empty = around(node(sized, vec![]));
                assert_eq!(
                    charges(&page),
                    charges(&empty),
                    "declined {size:?} {ratio} {known}"
                );
            }
        }
    }
}

/// A grid as high as its row is as wide as its image at that height, 90 by the ratio of 2.
#[test]
fn a_grid_of_known_height_is_as_wide_as_the_image_that_fills_it() {
    let mut image = style(Display::Block);
    image.size = [LengthValue::Percent(1.); 2];
    let mut row = style(Display::Flex);
    row.size[1] = px(90.);
    let grid = node(style(Display::Grid), vec![host_image(image)]);
    let size = [0., 0., 180., 90.];
    assert_boxes(node(row, vec![grid]), &[[0., 0., 320., 90.], size, size]);
}

/// While the width of the box around it is not known, a percentage maximum of an image is none and
/// a percentage minimum is nothing, though the least width it adds is then nothing too
/// (CSS Sizing 3 §5.2.2).
#[test]
fn a_box_as_wide_as_an_image_leaves_out_the_percentages_that_limit_it() {
    let half = LengthValue::Percent(0.5);
    type Shape = (fn(&mut BoxStyle, LengthValue), [[f32; 3]; 2]);
    // The width of the box, then the size of the image, in a column of no width and in one of 320.
    let shapes: [Shape; 6] = [
        (
            |s, _| (s.size[0], s.max_size[0]) = (px(80.), px(50.)),
            [[50., 50., 25.]; 2],
        ),
        (
            |s, half| (s.size[0], s.max_size[0]) = (px(80.), half),
            [[50., 25., 12.5], [80., 40., 20.]],
        ),
        (
            |s, half| (s.size[0], s.min_size[0]) = (px(10.), half),
            [[50., 25., 12.5]; 2],
        ),
        (
            |s, half| (s.size, s.max_size[0]) = ([px(80.), px(30.)], half),
            [[50., 25., 30.], [80., 40., 30.]],
        ),
        (
            |s, half| (s.size, s.min_size[0]) = ([px(10.), px(30.)], half),
            [[50., 25., 30.]; 2],
        ),
        (
            |s, _| {
                let sum = calculations(&mut CalcTable::default())[0];
                (s.size[0], s.max_size[0]) = (px(80.), sum);
            },
            [[50., 11., 5.5], [80., 14., 7.]],
        ),
    ];
    for (which, (edit, expected)) in shapes.into_iter().enumerate() {
        for (width, expected) in [0., 320.].into_iter().zip(expected) {
            let mut image = style(Display::Block);
            edit(&mut image, half);
            let mut root = fitted(width, FlexDirection::Column, &image);
            root.2[0].0 = style(Display::Block);
            for layout in LAYOUTS {
                let boxes = boxes(&layout(&root));
                let [_, _, w, h] = boxes[2];
                assert_eq!([boxes[1][2], w, h], expected, "{which} in {width}");
            }
        }
    }
}

/// A row of a definite height gives it to a column, whose content width still counts an image with
/// its natural width, also where the height shrinks the image to nothing. The boxes are Chromium's
/// and Firefox's.
#[test]
fn a_column_is_as_wide_as_an_image_that_its_height_shrinks() {
    for (height, image) in [(10., [0., 0.]), (12., [4., 2.]), (40., [60., 30.])] {
        let mut grows = style(Display::Block);
        grows.flex_grow = 1.;
        grows.align_self = AlignSelf::Start;
        grows.overflow = [Overflow::Hidden; 2];
        let mut rigid = style(Display::Block);
        rigid.flex_shrink = 0.;
        rigid.size[0] = px(20.);
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        let mut row = style(Display::Flex);
        row.size[1] = px(height);
        let content = node(column, vec![host_image(grows), host_image(rigid)]);
        let root = node(style(Display::Block), vec![node(row, vec![content])]);
        for layout in LAYOUTS {
            let boxes = boxes(&layout(&root));
            let [_, _, w, h] = boxes[3];
            assert_eq!((boxes[2][2], [w, h]), (40., image), "at {height}");
        }
    }
}

/// A flex basis of zero makes the height of a row in a column definite, though it is that of the
/// row's content. An image that the row shrinks is then at least as wide as that height and its
/// ratio make it, up to the width that its style gives. The boxes are Chromium's and Firefox's.
#[test]
fn an_image_in_a_row_from_a_basis_of_zero_follows_the_height_of_the_row() {
    let mut given = style(Display::Block);
    given.size[0] = px(44.);
    for (basis, words, image) in [(px(0.), 166., 44.), (LengthValue::Auto, 170., 40.)] {
        let mut row = style(Display::Flex);
        row.flex_basis = basis;
        let content = node(style(Display::Block), vec![text(style(Display::Block))]);
        let row = node(row, vec![content, host_image(given.clone())]);
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        column.size[0] = px(210.);
        let line = [0., 0., words, 32.];
        assert_boxes(
            node(style(Display::Block), vec![node(column, vec![row])]),
            &[
                [0., 0., 320., 32.],
                [0., 0., 210., 32.],
                [0., 0., 210., 32.],
                line,
                line,
                [words, 0., image, 32.],
            ],
        );
    }
}

/// A drawing that has a ratio and no size takes one size from the other, which its style or its
/// container gives, as an image of that ratio does, and for the same work.
#[test]
fn a_drawing_with_one_size_is_laid_out_as_an_image() {
    let auto = LengthValue::Auto;
    let half = LengthValue::Percent(0.5);
    let shapes: [fn(&mut BoxStyle); 7] = [
        |s| s.size[0] = px(80.),
        |s| s.size[1] = px(10.),
        |s| (s.size[0], s.max_size[0]) = (px(80.), px(60.)),
        |s| (s.size[0], s.max_size[1]) = (px(80.), px(15.)),
        |s| {
            s.box_sizing = BoxSizing::BorderBox;
            (s.size[1], s.padding[0], s.padding[3]) = (px(10.), px(4.), px(6.));
        },
        |s| (s.size, s.flex_shrink) = ([px(80.), px(30.)], 0.),
        |s| (s.position, s.size[0], s.inset[1]) = (Position::Absolute, px(24.), px(2.)),
    ];
    let mut containers = vec![style(Display::Block), columns(Display::Grid, &[60., 60.])];
    for direction in [FlexDirection::Row, FlexDirection::Column] {
        for align in [AlignItems::Stretch, AlignItems::Center] {
            let mut flex = style(Display::Flex);
            (flex.flex_direction, flex.align_items) = (direction, align);
            containers.push(flex);
        }
    }
    let charges = |root: &Node| solve_and_charge(root, u32::MAX).1;
    let check = |container: &BoxStyle, drawn: &BoxStyle, width: LengthValue| {
        let [drawing, image] = [Source::ViewBox(2), Source::Loaded].map(|source| {
            let mut drawn = host_image(drawn.clone());
            drawn.1 = source;
            let mut container = container.clone();
            container.position = Position::Relative;
            container.size[0] = width;
            let mut beside = style(Display::Block);
            beside.size = [px(50.), px(10.)];
            let root = node(container, vec![drawn, node(beside, vec![])]);
            node(columns(Display::Grid, &[300.]), vec![root])
        });
        let at = format!("{:?} {width:?} {:?}", container.display, drawn.size);
        let expected = boxes(&solve(&image, 1));
        for layout in LAYOUTS {
            assert_eq!(boxes(&layout(&drawing)), expected, "{at}");
        }
        assert_eq!(charges(&drawing), charges(&image), "{at}");
    };
    for container in &containers {
        for edit in shapes {
            for width in [auto, px(200.)] {
                let mut drawn = style(Display::Block);
                edit(&mut drawn);
                check(container, &drawn, width);
            }
        }
        let mut drawn = style(Display::Block);
        drawn.size[0] = half;
        check(container, &drawn, px(200.));
    }
    // Its column gives it a width.
    let stretched = |container: BoxStyle| {
        let mut drawing = host_image(style(Display::Block));
        drawing.1 = Source::ViewBox(5);
        node(container, vec![drawing])
    };
    let mut column = containers[4].clone();
    column.size[0] = px(200.);
    let root = stretched(column);
    for layout in LAYOUTS {
        assert_eq!(boxes(&layout(&root))[1], [0., 0., 200., 40.]);
    }
    assert_cold_with_flex(&root);
}

/// An image whose style gives it a ratio is laid out as one that takes the ratio of its source, and
/// for the same work.
#[test]
fn an_image_with_a_ratio_of_its_own_is_laid_out_as_another() {
    let [half, auto] = [LengthValue::Percent(0.5), LengthValue::Auto];
    let wide = |style: BoxStyle| {
        let mut image = host_image(style);
        image.0.aspect_ratio = Some(AspectRatio::new(4., 1.));
        image.0.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: false,
        };
        image
    };
    // What the style gives, then the size in a container 200 wide.
    let shapes: [(fn(&mut BoxStyle, LengthValue), [f32; 2]); 7] = [
        (|s, _| s.size[0] = px(80.), [80., 20.]),
        (|s, half| s.size[0] = half, [100., 25.]),
        (|s, _| s.size[1] = px(10.), [40., 10.]),
        (
            |s, _| (s.size[0], s.max_size[0]) = (px(80.), px(60.)),
            [60., 15.],
        ),
        (
            |s, _| (s.size[0], s.max_size[1]) = (px(80.), px(15.)),
            [80., 15.],
        ),
        (
            |s, half| (s.size, s.max_size[1]) = ([half, LengthValue::Percent(1.)], px(15.)),
            [100., 15.],
        ),
        (
            |s, _| {
                s.box_sizing = BoxSizing::BorderBox;
                (s.size[0], s.padding[0], s.padding[3]) = (px(80.), px(4.), px(6.));
            },
            [80., 20.],
        ),
    ];
    let mut containers = vec![style(Display::Block), columns(Display::Grid, &[200.])];
    for direction in [FlexDirection::Row, FlexDirection::Column] {
        let mut flex = style(Display::Flex);
        (flex.flex_direction, flex.align_items) = (direction, AlignItems::Center);
        containers.push(flex);
    }
    for container in &containers {
        for (which, (edit, expected)) in shapes.iter().enumerate() {
            for width in [px(200.), auto] {
                let mut drawn = style(Display::Block);
                drawn.align_self = AlignSelf::FlexStart;
                edit(&mut drawn, half);
                // Left to the general solver: percentages of a height in a grid, and a width that a
                // height gives in a grid or a block.
                let skips = match container.display {
                    Display::Grid => drawn.size[1].is_percentage() || which == 2,
                    Display::Block => which == 2,
                    _ => false,
                };
                let page = |image| {
                    let mut around = container.clone();
                    around.size[0] = width;
                    // Without a width, the box is as wide as its content.
                    let mut row = style(Display::Flex);
                    row.align_items = AlignItems::FlexStart;
                    node(row, vec![node(around, vec![image])])
                };
                let at = format!("{:?} {which} {width:?}", container.display);
                let root = page(wide(drawn.clone()));
                let general = boxes(&solve(&root, 1));
                // A host can name the ratio of the style as that of the source.
                let mut named = wide(drawn.clone());
                named.0.leaf_sizing = LeafSizing::Replaced {
                    ratio_from_host: true,
                };
                let named = page(named);
                for layout in LAYOUTS {
                    assert_eq!(
                        boxes(&layout(&named)),
                        boxes(&solve(&named, 1)),
                        "named {at}"
                    );
                }
                if width == px(200.) {
                    assert_eq!(general[2][2..], *expected, "{at}");
                }
                for layout in LAYOUTS {
                    assert_eq!(boxes(&layout(&root)), general, "{at}");
                }
                let charges = |root| solve_and_charge(root, u32::MAX).1;
                let other = page(host_image(drawn.clone()));
                if !skips {
                    assert_eq!(charges(&root), charges(&other), "declined {at}");
                }
            }
        }
    }
}

/// A picture that fills a tile with a ratio costs as much as a box of its size.
#[test]
fn an_image_fills_a_tile_with_a_ratio() {
    for direction in [FlexDirection::Row, FlexDirection::Column] {
        for overflow in [Overflow::Hidden, Overflow::Visible] {
            let page = |image: Option<Node>| {
                let mut tile = style(Display::Flex);
                tile.aspect_ratio = Some(AspectRatio::new(1., 1.));
                tile.size[0] = px(100.);
                tile.overflow = [overflow; 2];
                let mut list = style(Display::Flex);
                list.flex_direction = direction;
                let mut filler = style(Display::Block);
                filler.size = [px(100.); 2];
                let inner = image.unwrap_or_else(|| node(filler, vec![]));
                node(list, vec![node(tile, vec![inner])])
            };
            let mut photo = style(Display::Block);
            photo.size = [LengthValue::Percent(1.); 2];
            let root = page(Some(host_image(photo.clone())));
            for layout in LAYOUTS {
                assert_eq!(boxes(&layout(&root))[2][2..], [100.; 2], "{direction:?}");
            }
            let charges = |root| solve_and_charge(root, u32::MAX).1;
            if overflow == Overflow::Hidden {
                assert_eq!(
                    charges(&root),
                    charges(&page(None)),
                    "declined {direction:?}"
                );
            } else if direction == FlexDirection::Column {
                // The content height of the tile is asked too, and a percentage of it is `auto`.
                photo.size[1] = LengthValue::Auto;
                let other = page(Some(host_image(photo)));
                assert_eq!(
                    charges(&root),
                    charges(&other),
                    "declined in a visible tile"
                );
            }
        }
    }
}

/// The ratio of a style takes a limited natural width back from the height that it gives it: 24 by
/// 33.594, which is 23.984 wide. A flex container counts it with 24.
#[test]
fn a_ratio_rounds_the_limited_natural_width_of_an_image() {
    for (display, wide) in [(Display::Block, 23.984375), (Display::Flex, 24.)] {
        for width in [LengthValue::Percent(1.), LengthValue::Auto] {
            let mut photo = style(Display::Block);
            (photo.size[0], photo.max_size[0]) = (width, px(24.));
            let mut photo = host_image(photo);
            photo.0.aspect_ratio = Some(AspectRatio::new(5., 7.));
            photo.0.leaf_sizing = LeafSizing::Replaced {
                ratio_from_host: false,
            };
            let mut row = style(Display::Flex);
            row.align_items = AlignItems::FlexStart;
            let root = node(row, vec![node(style(display), vec![photo])]);
            for layout in LAYOUTS {
                assert_eq!(boxes(&layout(&root))[1][2], wide, "{display:?} {width:?}");
            }
        }
    }
}

/// A flex container as wide as such an image takes its rounded width: 33.3 wide, the image is 24.953
/// high, which gives it a width of 33.281.
#[test]
fn a_flex_container_is_as_wide_as_an_image_whose_width_its_ratio_rounds() {
    let auto = LengthValue::Auto;
    for (limits, expected) in [([auto, px(33.3)], 33.28125), ([px(50.3), auto], 50.296875)] {
        let mut photo = style(Display::Block);
        (photo.min_size[0], photo.max_size[0]) = (limits[0], limits[1]);
        let mut photo = host_image(photo);
        photo.0.aspect_ratio = Some(AspectRatio::new(4., 3.));
        photo.0.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: false,
        };
        let mut column = style(Display::Flex);
        column.flex_direction = FlexDirection::Column;
        let mut around = column.clone();
        around.align_items = AlignItems::FlexStart;
        let root = node(around, vec![node(column, vec![photo])]);
        for layout in LAYOUTS {
            assert_eq!(boxes(&layout(&root))[1][2], expected, "{limits:?}");
        }
    }
}

/// The ratio takes the automatic minimum of an image that shrinks from its limited cross size: a row
/// of 30 shrinks one of 80 by 80 that is at most 5 high to its own width.
#[test]
fn a_ratio_gives_an_automatic_minimum_from_a_limited_cross_size() {
    for direction in [FlexDirection::Row, FlexDirection::Column] {
        let main = usize::from(direction == FlexDirection::Column);
        let mut photo = style(Display::Block);
        photo.size = [px(80.); 2];
        photo.max_size[1 - main] = px(5.);
        let mut photo = host_image(photo);
        photo.0.aspect_ratio = Some(AspectRatio::new(1., 1.));
        photo.0.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: false,
        };
        let mut list = style(Display::Flex);
        list.flex_direction = direction;
        list.size[main] = px(30.);
        let root = node(list, vec![photo]);
        let expected = [[30., 5.], [5., 30.]][main];
        for layout in LAYOUTS {
            assert_eq!(boxes(&layout(&root))[1][2..], expected, "{direction:?}");
        }
    }
}

/// Square pictures leave the columns of a grid their own widths, which can differ by a unit.
/// Square boxes would give each the height of the row.
#[test]
fn square_images_in_a_grid_keep_the_widths_of_its_columns() {
    let page = |ratio: bool| {
        let mut photo = style(Display::Block);
        photo.size[0] = LengthValue::Percent(1.);
        if ratio {
            photo.aspect_ratio = Some(AspectRatio::new(1., 1.));
        }
        photo.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: false,
        };
        let mut grid = style(Display::Grid);
        grid.size[0] = px(386.);
        grid.grid.columns = vec![GridTrackSize::Fr(1.); 3];
        node(
            grid,
            (0..4)
                .map(|_| Node(photo.clone(), Source::Loaded, vec![]))
                .collect(),
        )
    };
    let root = page(true);
    for layout in LAYOUTS {
        let boxes = boxes(&layout(&root));
        let widths = [128.65625, 128.671875, 128.671875, 128.65625];
        for (photo, width) in boxes[1..].iter().zip(widths) {
            assert_eq!(photo[2..], [width; 2], "{boxes:?}");
        }
    }
    let charges = |root| solve_and_charge(root, u32::MAX).1;
    assert_eq!(charges(&root), charges(&page(false)), "declined");
}

/// An image whose width is a percentage shrinks to its own edges where that width is not known. The
/// edges above and below it give it no width by the ratio, as they would a box.
#[test]
fn the_edges_above_an_image_give_it_no_least_width() {
    for (ratio, border) in [(2., 3), (1., 50)] {
        let mut photo = style(Display::Block);
        photo.size[0] = LengthValue::Percent(1.);
        photo.box_sizing = BoxSizing::BorderBox;
        photo.aspect_ratio = Some(AspectRatio::new(ratio, 1.));
        photo.leaf_sizing = LeafSizing::Replaced {
            ratio_from_host: false,
        };
        photo.border.top = units(border);
        photo.border.left = units(5);
        // An item that starts at nothing takes its automatic minimum.
        let mut holder = style(Display::Block);
        holder.flex_basis = px(0.);
        for depth in 1..3 {
            let mut image = Node(photo.clone(), Source::Loaded, vec![]);
            for _ in 1..depth {
                image = node(style(Display::Block), vec![image]);
            }
            let row = style(Display::Flex);
            let root = node(row, vec![node(holder.clone(), vec![image])]);
            for layout in LAYOUTS {
                assert_eq!(boxes(&layout(&root))[1][2], 5., "{ratio} {depth}");
            }
        }
    }
}
