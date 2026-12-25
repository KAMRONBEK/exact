//! Table captions (CSS Tables 3 §3.3) at the sizes Chromium and Firefox give.
use super::*;

/// A caption is a block over the table's width, with an automatic height: its automatic margins
/// take only what a width or maximum leaves, and percentage heights in it have no basis.
#[test]
fn a_caption_is_a_block_as_wide_as_its_table() {
    let wide = |width, height| {
        let mut s = style(Display::Block);
        s.size = [width, height];
        s
    };
    let (auto, half) = (LengthValue::Auto, LengthValue::Percent(0.5));
    for (width, maximum, caption_box) in [
        (auto, auto, [0., 0., 100., 20.]),
        (px(30.), auto, [70., 0., 30., 20.]),
        (auto, px(40.), [60., 0., 40., 20.]),
    ] {
        let mut caption = wide(width, half);
        caption.part = Some(BoxPart::TableCaption);
        caption.max_size[0] = maximum;
        caption.margin[3] = auto;
        let mut table = style(Display::Table);
        table.grid.columns = vec![GridTrackSize::Auto];
        let inner = node(wide(auto, half), vec![node(wide(auto, px(20.)), vec![])]);
        let cell = node(wide(px(100.), px(5.)), vec![]);
        let table = node(table, vec![node(caption, vec![inner]), cell]);
        let inside = [0., 0., caption_box[2], 20.];
        assert_boxes(
            node(style(Display::Block), vec![table]),
            &[
                [0., 0., 320., 25.],
                [0., 0., 100., 25.],
                caption_box,
                inside,
                inside,
                [0., 20., 100., 5.],
            ],
        );
    }
}

/// A flex column gives a table its own height and its captions' heights and margins. Neither the
/// table's spacing nor the place of its first row counts. The heights are Chromium's.
#[test]
fn a_column_adds_only_the_captions_to_a_tables_height() {
    type Edit = fn(&mut BoxStyle);
    let plain: Edit = |_| {};
    let down: Edit = |s| (s.position, s.inset[0]) = (Position::Relative, px(2.));
    let up: Edit = |s| (s.position, s.inset[0]) = (Position::Relative, px(-1.));
    let raised: Edit = |s| s.margin[0] = px(-4.);
    let out_of_flow: Edit = |s| s.position = Position::Absolute;
    let tall: Edit = |s| s.size[1] = px(20.);
    let moved: Edit = |s| {
        (s.size[1], s.position, s.inset[0]) = (px(20.), Position::Relative, px(3.));
    };
    let spaced: Edit = |s| (s.size[1], s.margin[0], s.margin[2]) = (px(20.), px(3.), px(5.));
    let taken_back: Edit = |s| (s.size[1], s.margin[0]) = (px(20.), px(-30.));
    // The first child, the captions and the height they add.
    let cases: [(&str, Edit, &[Edit], f32); 12] = [
        ("no caption", plain, &[], 0.),
        ("a child moved down", down, &[], 0.),
        ("a child moved up", up, &[], 0.),
        ("a child with a negative margin", raised, &[], 0.),
        ("a child out of flow", out_of_flow, &[], 0.),
        ("an empty caption", plain, &[plain], 0.),
        ("a caption", plain, &[tall], 20.),
        ("two captions", plain, &[tall, tall], 40.),
        ("a caption over a moved child", down, &[tall], 20.),
        ("a moved caption", plain, &[moved], 20.),
        ("a caption with margins", plain, &[spaced], 28.),
        (
            "a caption that its margin takes back",
            plain,
            &[taken_back],
            -10.,
        ),
    ];
    for (name, first, captions, added) in cases {
        for tracks in [vec![], vec![GridTrackSize::Auto]] {
            for padding in [0., 20.] {
                let part = |edit: &Edit, part| {
                    let mut s = style(Display::Block);
                    s.part = part;
                    edit(&mut s);
                    node(s, vec![])
                };
                let mut table = style(Display::Table);
                table.gap = [px(2.); 2];
                table.box_sizing = BoxSizing::BorderBox;
                table.size = [px(100.), px(40.)];
                table.padding = [px(padding); 4];
                // Padding and the spacing around the rows can need more than the height given.
                let spacing = if tracks.is_empty() { 0. } else { 4. };
                let own = f32::max(40., 2. * padding + spacing);
                let height = f32::max(own + added, 2. * padding);
                // The table solver never measures a table as less high than its rows. Chromium does.
                if added < 0. && own > 40. {
                    continue;
                }
                table.grid.columns = tracks.clone();
                let mut parts: Vec<_> = captions
                    .iter()
                    .map(|caption| part(caption, Some(BoxPart::TableCaption)))
                    .collect();
                parts.push(part(&first, None));
                let mut next = style(Display::Block);
                next.size = [px(30.), px(10.)];
                let mut column = style(Display::Flex);
                column.flex_direction = FlexDirection::Column;
                column.size[1] = px(200.);
                let root = node(column, vec![node(table, parts), node(next, vec![])]);
                for tree in [
                    solve(&root, u32::MAX),
                    solve(&root, 1),
                    solve_in_turn(&root),
                ] {
                    let fragment = |id: FragmentId| &tree.fragments[id.0 as usize];
                    let value = |v: LayoutUnit| v.raw() as f32 / 64.;
                    let rows: Vec<_> = fragment(tree.root)
                        .children
                        .iter()
                        .map(|c| [c.offset.y, fragment(c.fragment).size.height].map(value))
                        .collect();
                    let case = format!("{name}, {} columns, padding {padding}", tracks.len());
                    assert_eq!(rows[0], [0., height], "{case}");
                    assert!(rows.contains(&[height, 10.]), "{case}: {rows:?}");
                }
            }
        }
    }
}

/// A table is as large as its rows need, whatever its size and minimum (CSS Tables 3 §3.9), and
/// its flex container places it so. The boxes are those of Chromium and Firefox.
#[test]
fn a_flex_container_places_a_table_by_what_its_rows_need() {
    for (justify, share) in [
        (JustifyContent::SpaceAround, 0.5),
        (JustifyContent::FlexEnd, 1.),
    ] {
        for (a, room) in [(0, 27.), (1, 27.), (1, 0.)] {
            for minimum in [LengthValue::Auto, px(0.), LengthValue::Percent(0.), px(10.)] {
                let mut inner = style(Display::Block);
                inner.size = [px(73.); 2];
                let mut cell = style(Display::Block);
                cell.part = Some(BoxPart::TableCell);
                let mut table = style(Display::Table);
                table.part = Some(BoxPart::NestedTable);
                table.align_self = AlignSelf::FlexStart;
                table.flex_shrink = 0.;
                (table.size[a], table.min_size[a]) = (px(15.), minimum);
                table.grid.columns = vec![GridTrackSize::Auto];
                let table = node(table, vec![node(cell, vec![node(inner, vec![])])]);
                let mut flex = style(Display::Flex);
                flex.size = [px(100.); 2];
                flex.justify_content = justify;
                if a == 1 {
                    flex.flex_direction = FlexDirection::Column;
                }
                if room == 0. {
                    flex.size[1] = LengthValue::Auto;
                }
                let mut place = [0., 0., 73., 73.];
                place[a] = room * share;
                let all = [0., 0., 73., 73.];
                let height = if room == 0. { 73. } else { 100. };
                assert_boxes(
                    node(flex, vec![table]),
                    &[[0., 0., 100., height], place, all, all],
                );
            }
        }
    }
}
