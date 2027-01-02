//! The fresh-layout law of the delegated seam (LLP 1190 C4), generated over a forest.
//!
//! After every turn of a generated sequence, kept or refused, everything the core
//! publishes from layout is what a fresh session built in the final state publishes:
//! each box's output whole, its scroll port, and the frame the driver last emitted for
//! it (rectangle, baseline, first line, participation and scroll bounds). A turn a
//! solver refuses is refused alike, under the same name, by a fresh session built in
//! the state the turn would have left; a turn the kept job lays out is laid out fresh.
//! A page set aside keeps the box of an earlier layout, so while there is one the fresh
//! session is built in the state before it and takes the turns since (`generated::pages`).
//! A reversed scroller may also be refused for a state that the turn only passes through:
//! its style is checked when it is written, and no turn of an app passes through one.
//! No table is drawn straight in a table, a row group or a row, as the compiler lets a table
//! hold another only in its caption or its cells. A popover around two such tables keeps the
//! baseline of the layout before when its position changes, and no app can hold them.
//! A turn refused part-way (before any layout) or wholly (after its layout was read)
//! is rolled back, and the driver's tables and its kept job, written out whole, are
//! then what they were before it.
//!
//! The trees and edits are drawn by `generated`, from the tables admission reads: every
//! node kind, every edit the core hands the driver and every admitted property value
//! that reaches it; the coverage check fails for any of them never produced.
//!
//! The seeds are driver doubles: one withholds a frame, one keeps the scroll range of
//! a box whose frame stands, one leaves an edit behind a rollback.
#![forbid(unsafe_code)]
mod generated;
use generated::{sequence, Coverage, Draw, Seed};

const SEQUENCES: u64 = 96;
/// Sequences of a day that found a fault or a gap in the law.
const FOUND: [(u64, Draw); 15] = [
    (0x5467_672e_922a_2097, Draw::Boxes),
    (0xadbd_2f69_ad2d_1c60, Draw::Boxes),
    (0xee79_83b4_0024_f6c1, Draw::Boxes),
    (0x2c34_7618_ee6c_8c22, Draw::Pages),
    (0xe5bd_5cec_4bd2_329b, Draw::Pages),
    (0x476f_33ec_7c30_9e76, Draw::Boxes),
    (0x2219_f630_36bf_1bc4, Draw::Boxes),
    (0x315e_1125_2eb0_2265, Draw::Boxes),
    (0xc3ac_ed17_ef20_98b9, Draw::Pages),
    (0x40f8_bdc0_eb8a_fb38, Draw::Boxes),
    (0x10b9_235c_4ba2_cae9, Draw::Boxes),
    (0x860c_86e4_e125_fb18, Draw::Boxes),
    (0x412c_7d09_0ac0_09f1, Draw::Boxes),
    (0xf34b_38c0_6e16_21af, Draw::Pages),
    (0x4540_21de_755d_453b, Draw::Lines),
];
const TURNS: usize = 48;

/// The first sequences are the fixed ones, and each day has as many of its own: each number
/// is drawn without the edits of a host's pages and with them, and of every four one also from
/// a long list and one as boxes that move. The other two also draw inline flex boxes.
fn seeds(day: u64) -> impl Iterator<Item = (u64, Draw)> {
    (day * SEQUENCES + 1..=(day + 1) * SEQUENCES).flat_map(|i| {
        let bits = i.wrapping_mul(0x9e37_79b9_7f4a_7c15);
        let fourth = [Draw::Lists, Draw::Moves, Draw::Lines, Draw::Lines].get(i as usize % 4);
        [(bits, Draw::Boxes), (bits, Draw::Pages)]
            .into_iter()
            .chain(fourth.map(|&draw| (bits, draw)))
    })
}

/// What the sequences compare and draw, and those that fail.
fn drawn(seeds: impl Iterator<Item = (u64, Draw)>) -> ([usize; 6], Coverage, Vec<String>) {
    let mut total = [0; 6];
    let mut coverage = Coverage::default();
    let mut failures = Vec::new();
    for (bits, draw) in seeds {
        match sequence(bits, Seed::None, TURNS, false, draw, &mut coverage) {
            Ok(counts) => (0..6).for_each(|i| total[i] += counts[i]),
            Err(failure) => failures.push(format!("{draw:?} {failure}")),
        }
    }
    for failure in &failures {
        let first: String = failure.lines().take(4).collect::<Vec<_>>().join("\n  ");
        println!("FAILS {first}");
    }
    (total, coverage, failures)
}

/// The sequences of today (UTC). Two hourly units name this test; a result that changes with
/// the date has no place in a unit whose pass stands for a tree. Each platform admits other
/// values, so the same day draws other sequences on macOS than on Linux. A sequence that fails
/// joins `FOUND` with its repair, and the fault can be older than the commit that it is found on.
#[test]
#[ignore = "changes with the date"]
fn everything_published_is_a_fresh_layout_for_the_sequences_of_the_day() {
    let today = || std::time::UNIX_EPOCH.elapsed().unwrap().as_secs() / 86_400;
    let day = std::env::var("EXACT_FRESH_DAY").map_or_else(|_| today(), |n| n.parse().unwrap());
    let failures = drawn(seeds(day)).2;
    let failed: Vec<_> = failures
        .iter()
        .filter_map(|f| f.split(": ").next())
        .collect();
    assert!(
        failed.is_empty(),
        "day {day} on {}, {failed:?}; draw it again there with EXACT_FRESH_DAY={day} cargo test --release -p exact-core-layout --test all fresh::everything_published_is_a_fresh_layout_for_the_sequences_of_the_day -- --ignored --nocapture",
        std::env::consts::OS
    );
}

#[test]
fn everything_published_is_a_fresh_layout_after_every_generated_turn() {
    let (total, coverage, failures) = drawn(seeds(0).chain(FOUND));
    let sequences = seeds(0).chain(FOUND).count();
    println!(
        "LAW fresh, forest: {sequences} sequences of {TURNS} turns; {} boxes compared whole; {} turns kept, {} refused part-way, {} refused wholly, {} refused by a solver and alike fresh; {} sequences fail",
        total[0], total[1], total[2], total[3], total[4], failures.len()
    );
    println!("COVERAGE {}", coverage.summary());
    assert!(
        coverage.unsent_promotions_in_flight > 0,
        "no promotion of a previously updated child during flight"
    );
    println!(
        "Promotions of unsent child updates during flight: {}",
        coverage.unsent_promotions_in_flight
    );
    let missing = coverage.missing();
    assert!(missing.is_empty(), "never generated: {missing:?}");
    assert!(
        failures.is_empty(),
        "{} of {sequences} sequences fail",
        failures.len()
    );
    assert!(total[2] > 0 && total[3] > 0, "both refusals are generated");
    for (seed, name) in [
        (Seed::StaleFrame, "withheld frame"),
        (Seed::LeftEdit, "left edit"),
        (Seed::StaleScroll, "stale scroll range"),
        (
            Seed::RefusesAlone,
            "a refusal a fresh session does not make",
        ),
    ] {
        for draw in [
            Draw::Boxes,
            Draw::Pages,
            Draw::Lists,
            Draw::Moves,
            Draw::Lines,
        ] {
            let drawn = |s| sequence(s, seed, TURNS, false, draw, &mut Coverage::default());
            let refused = (1..=SEQUENCES)
                .find_map(|s| drawn(s).err())
                .unwrap_or_else(|| panic!("the seed is found: {name}, {draw:?}"));
            println!(
                "SEED {name}, {draw:?}: {}",
                refused.lines().next().unwrap_or_default()
            );
        }
    }
}

/// The coverage check is seen to fail: a generator that never removes a native button
/// with its caption, never draws one property, or never puts an inline flex box in a line, is
/// named by it.
#[test]
fn the_coverage_check_names_what_was_never_generated() {
    let mut coverage = Coverage::default();
    sequence(
        0x9e37_79b9_7f4a_7c15,
        Seed::None,
        TURNS,
        false,
        Draw::Boxes,
        &mut coverage,
    )
    .ok();
    let mut without_caption = coverage.clone();
    without_caption.edits[3] = 0;
    assert!(without_caption
        .missing()
        .contains(&"edit remove, promoting a caption".to_string()));
    let mut without_property = coverage.clone();
    let (property, _) = exact_core::style_ir::admitted::layout_values()[0];
    without_property.properties.remove(&property);
    assert!(without_property
        .missing()
        .contains(&format!("property {property:?}")));
    // `Draw::Boxes` draws no inline flex box.
    let missing = coverage.missing();
    assert!(missing.contains(&"an inline flex box in a line".to_string()));
    let mut without_kind = coverage;
    without_kind.kinds[2] = 0;
    assert!(without_kind.missing().contains(&"kind Field".to_string()));
}

/// The sequence that found a keyed row placed among the captions of a native button
/// ignored: the rows kept their order of mounting, and when the button was removed the
/// holder's first child was the wrong one, its baseline 2 where a fresh session's is 12.
#[test]
fn a_caption_moved_among_its_buttons_captions_keeps_its_place() {
    let found = sequence(
        0xd533_6963_eefb_a1f8,
        Seed::None,
        40,
        false,
        Draw::Boxes,
        &mut Coverage::default(),
    );
    assert!(found.is_ok(), "{}", found.unwrap_err());
}

#[test]
fn a_promoted_child_publishes_its_rectangle_in_its_own_viewport() {
    use exact_core::layout_seam::{Constraints, LayoutKind};
    use exact_core::style_ir::{StylePropId, StyleValue};
    let (mut s, _) = generated::session(Seed::None, 0);
    let (parent, child) = s
        .turn(|t| {
            let parent = t.layout_node(
                "",
                None,
                LayoutKind::Container,
                Constraints::new(6400, 6400),
                generated::site(&[(StylePropId::PADDING, StyleValue::Length(640))]),
            )?;
            let child = t.layout_node(
                "a",
                Some(parent),
                LayoutKind::Text,
                Constraints::new(3200, 3200),
                Default::default(),
            )?;
            Ok((parent, child))
        })
        .unwrap();
    let before = s.reader().get(child).unwrap().layout.unwrap();
    assert_eq!((before.parent, before.rect.y), (Some(parent), 640));
    let first = s.take_revision().unwrap();
    s.acknowledge(first.epoch).unwrap();
    s.turn(|t| t.remove(parent)).unwrap();
    let after = s.reader().get(child).unwrap().layout.unwrap();
    let (mut fresh, _) = generated::session(Seed::None, 0);
    let root = fresh
        .turn(|t| {
            t.layout_node(
                "a",
                None,
                LayoutKind::Text,
                Constraints::new(3200, 3200),
                Default::default(),
            )
        })
        .unwrap();
    assert_eq!(after, fresh.reader().get(root).unwrap().layout.unwrap());
    let delta = s.take_revision().unwrap();
    assert!(
        delta.delta.records().any(|(edit, _)| matches!(edit,
        exact_core::scene_delta::NodeEdit::Updated(n) if n.id == child && n.layout == Some(after)))
    );
}

/// The positioned box holds its size and is laid out before the box around it goes, so the
/// change inside it is reported first.
#[test]
fn a_box_changed_in_the_turn_that_hides_it_is_gone() {
    use exact_core::layout_seam::{Constraints, LayoutKind::Container};
    use exact_core::style_ir::{Display, StylePropId as P, StyleValue as V};
    let (mut s, _) = generated::session(Seed::None, 0);
    let display = |display| generated::site(&[(P::DISPLAY, V::Display(display))]);
    let sized =
        |width| generated::site(&[(P::WIDTH, V::Length(width)), (P::HEIGHT, V::Length(640))]);
    let (around, inside) = s
        .turn(|t| {
            let bounds = Constraints::new(20480, 20480);
            let positioned = [
                (P::POSITION, V::Keyword(2)),
                (P::WIDTH, V::Length(12800)),
                (P::HEIGHT, V::Length(1280)),
            ];
            let mut node = |parent, style| t.layout_node("", parent, Container, bounds, style);
            let root = node(None, Default::default())?;
            let around = node(Some(root), display(Display::Grid))?;
            let holder = node(Some(around), generated::site(&positioned))?;
            Ok((around, node(Some(holder), sized(6400))?))
        })
        .unwrap();
    assert_eq!(s.layout_output(inside).unwrap().rect.width, 6400);
    s.turn(|t| {
        t.set_layout_style(inside, sized(9600))?;
        t.set_layout_style(around, display(Display::None))
    })
    .unwrap();
    assert_eq!(s.layout_output(inside).unwrap().rect, Default::default());
    s.turn(|t| {
        t.set_layout_style(inside, sized(3200))?;
        t.set_layout_style(around, display(Display::Grid))
    })
    .unwrap();
    assert_eq!(s.layout_output(inside).unwrap().rect.width, 3200);
}

#[test]
fn a_dialog_tracks_only_its_own_root() {
    use exact_core::{
        layout_seam::{Constraints, LayoutKind::*},
        CoreSession,
    };
    let bounds = |width| Constraints::new(width * 64, 480 * 64);
    for kind in [Dialog, Container] {
        let mut s = CoreSession::new(1);
        s.set_layout_factory(Some(exact_core_layout::driver_all_without_inline));
        let (owner, other, dialog) = s
            .turn(|t| {
                let a = t.layout_node("", None, Container, bounds(320), Default::default())?;
                let b = t.layout_node("", None, Container, bounds(400), Default::default())?;
                let d = t.layout_node("", Some(a), kind, Default::default(), Default::default())?;
                Ok((a, b, d))
            })
            .unwrap();
        if kind == Container {
            s.turn(|t| t.dialog_block(dialog, true)).unwrap();
        }
        let width = |s: &CoreSession| s.layout_output(dialog).unwrap().rect.width;
        assert_eq!(width(&s), 320 * 64);
        for (root, expected) in [(other, 320), (owner, 500)] {
            s.turn(|t| t.constrain_root(root, bounds(500))).unwrap();
            assert_eq!(width(&s), expected * 64);
        }
    }
}

#[test]
fn a_table_promoted_out_of_a_caption_forms_its_children_like_a_fresh_table() {
    use exact_core::layout_seam::{Constraints, LayoutKind};
    use exact_core::style_ir::{Display, StylePropId, StyleValue};
    let layout = |owner: Option<LayoutKind>| {
        let (mut s, _) = generated::session(Seed::None, 0);
        let (parent, table, child) = s
            .turn(|t| {
                let parent = owner
                    .map(|kind| {
                        t.layout_node(
                            "",
                            None,
                            kind,
                            Constraints::new(6400, 6400),
                            Default::default(),
                        )
                    })
                    .transpose()?;
                let table = t.layout_node(
                    "",
                    parent,
                    LayoutKind::Table,
                    Constraints::default(),
                    generated::site(&[(StylePropId::DISPLAY, StyleValue::Display(Display::Grid))]),
                )?;
                let child = t.layout_node(
                    "",
                    Some(table),
                    LayoutKind::Container,
                    Constraints::default(),
                    generated::site(&[(StylePropId::HEIGHT, StyleValue::Length(2560))]),
                )?;
                Ok((parent, table, child))
            })
            .unwrap();
        s.turn(|t| {
            if let Some(parent) = parent {
                t.remove(parent)?;
            }
            t.layout_node(
                "",
                Some(table),
                LayoutKind::Svg,
                Constraints::default(),
                Default::default(),
            )
        })
        .unwrap();
        [table, child].map(|node| s.reader().get(node).unwrap().layout.unwrap().rect)
    };
    let fresh = layout(None);
    for owner in [LayoutKind::Svg, LayoutKind::Button] {
        assert_eq!(layout(Some(owner)), fresh, "{owner:?}");
    }
}

/// A root 10 from the origin, and in it a box around a dialog and a 20-high box. The dialog
/// holds a positioned box.
fn with_dialog(s: &mut exact_core::CoreSession) -> [exact_core::SlotId; 4] {
    use exact_core::layout_seam::{Constraints, LayoutKind::*};
    use exact_core::style_ir::{StylePropId as P, StyleValue as V};
    s.turn(|t| {
        let mut node = |parent, kind, style: &[_]| {
            let bounds = Constraints::new(320 * 64, 480 * 64);
            t.layout_node("", parent, kind, bounds, generated::site(style))
        };
        let root = node(None, Container, &[(P::MARGIN_LEFT, V::Length(640))])?;
        let around = node(Some(root), Container, &[])?;
        let dialog = node(Some(around), Dialog, &[])?;
        let after = node(Some(around), Container, &[(P::HEIGHT, V::Length(1280))])?;
        let inside = [(P::POSITION, V::Keyword(2)), (P::HEIGHT, V::Length(1280))];
        Ok([
            around,
            dialog,
            after,
            node(Some(dialog), Container, &inside)?,
        ])
    })
    .unwrap()
}

/// The slots of removed boxes are taken again, so a row group can have a lower one than the
/// table it is in. When it becomes a flex box, its rows leave the table's grid all the same.
#[test]
fn rows_leave_a_table_whose_row_group_has_the_lower_slot() {
    use exact_core::layout_seam::{Constraints, LayoutKind::*};
    use exact_core::style_ir::{Display::Flex, StylePropId as P, StyleValue as V};
    let bounds = Constraints::new(320 * 64, 480 * 64);
    let flex = || generated::site(&[(P::DISPLAY, V::Display(Flex))]);
    let row = || generated::site(&[(P::HEIGHT, V::Length(640))]);
    let (mut s, _) = generated::session(Seed::None, 0);
    let plain = Default::default;
    let removed = s
        .turn(|t| t.layout_node("", None, Container, bounds, plain()))
        .unwrap();
    let table = s
        .turn(|t| t.layout_node("", None, Table, bounds, plain()))
        .unwrap();
    s.turn(|t| t.remove(removed)).unwrap();
    let group = s
        .turn(|t| {
            let group = t.layout_node("", Some(table), TableBody, bounds, plain())?;
            t.layout_node("", Some(group), TableRow, bounds, row())?;
            Ok(group)
        })
        .unwrap();
    assert!(group.slot < table.slot);
    s.turn(|t| t.set_layout_style(group, flex())).unwrap();
    // The row's 10 px and 2 px of spacing above and below its only row.
    assert_eq!(s.layout_output(table).unwrap().rect.height, 14 * 64);
}

/// A button fits its content in a block and fills the width of a flex box or grid. It asks
/// again when the box around it changes without a style of its own: a row given to a row
/// group, and a page that is shown again.
#[test]
fn a_button_follows_the_display_of_the_box_around_it() {
    use exact_core::layout_seam::{Constraints, LayoutKind::*, MONOSPACE};
    use exact_core::style_ir::{StylePropId as P, StyleValue as V};
    let bounds = Constraints::new(320 * 64, 480 * 64);
    let pad = || generated::site(&[(P::PADDING, V::Length(64))]);
    let (mut s, _) = generated::session(Seed::None, 0);
    let (group, button) = s
        .turn(|t| {
            let table = t.layout_node("", None, Table, bounds, Default::default())?;
            let group = t.layout_node("", Some(table), TableBody, bounds, Default::default())?;
            t.layout_node("", Some(group), ProgressBar, bounds, Default::default())?;
            Ok((
                group,
                t.layout_node("Row", Some(group), ButtonBox, bounds, pad())?,
            ))
        })
        .unwrap();
    s.turn(|t| t.layout_node("", Some(group), TableRow, bounds, Default::default()))
        .unwrap();
    assert_eq!(s.layout_output(button).unwrap().rect.width, 2 * 64);

    let mut s = exact_core::CoreSession::with_text_measurer(1, Box::new(MONOSPACE));
    s.set_layout_driver(Some(Box::new(exact_core_layout::inspectable_driver())));
    let page = s
        .turn(|t| t.layout_node("", None, Container, bounds, Default::default()))
        .unwrap();
    s.turn(|t| t.set_covered(page, true)).unwrap();
    let button = s
        .turn(|t| t.layout_node("Row", Some(page), ButtonBox, bounds, pad()))
        .unwrap();
    s.turn(|t| t.set_covered(page, false)).unwrap();
    assert_eq!(s.layout_output(button).unwrap().rect.width, 2 * 64);
}

/// A positioned button in a page set aside is held too. It is in the flow when the page is put
/// back, and fits its content there.
#[test]
fn a_button_that_enters_the_flow_of_a_page_aside_fits_its_content() {
    use exact_core::layout_seam::{Constraints, LayoutKind::*};
    use exact_core::style_ir::{StylePropId as P, StyleValue as V};
    let bounds = Constraints::new(320 * 64, 480 * 64);
    let plain = Default::default;
    let absolute = generated::site(&[(P::POSITION, V::Keyword(2))]);
    let (mut s, _) = generated::session(Seed::None, 0);
    let (page, button) = s
        .turn(|t| {
            let root = t.layout_node("", None, Container, bounds, plain())?;
            let page = t.layout_node("", Some(root), Container, bounds, plain())?;
            let button = t.layout_node("", Some(page), ButtonBox, bounds, absolute)?;
            t.layout_node("Go", Some(button), Text, bounds, plain())?;
            Ok((page, button))
        })
        .unwrap();
    s.turn(|t| t.set_aside(page, true)).unwrap();
    s.turn(|t| t.set_layout_style(button, plain())).unwrap();
    s.turn(|t| t.set_aside(page, false)).unwrap();
    assert_eq!(s.layout_output(button).unwrap().rect.width, 2 * 8 * 64);
}

/// A dialog has a viewport of its own, which goes when it becomes a box. A page set aside in
/// that turn was still laid out in it.
#[test]
fn a_page_is_set_aside_in_the_turn_that_removes_its_viewport() {
    use exact_core::layout_seam::{Constraints, LayoutKind::*};
    let bounds = Constraints::new(320 * 64, 480 * 64);
    let plain = Default::default;
    let (mut s, _) = generated::session(Seed::None, 0);
    let (dialog, page) = s
        .turn(|t| {
            let root = t.layout_node("", None, Container, bounds, plain())?;
            let dialog = t.layout_node("", Some(root), Dialog, bounds, plain())?;
            let page = t.layout_node("", Some(dialog), Container, bounds, plain())?;
            t.layout_node("Row", Some(page), Text, bounds, plain())?;
            Ok((dialog, page))
        })
        .unwrap();
    let held = s.layout_output(page).unwrap().rect;
    s.turn(|t| {
        t.dialog_block(dialog, false)?;
        t.set_aside(page, true)
    })
    .unwrap();
    assert_eq!(s.layout_output(page).unwrap().rect, held);
}

#[test]
fn a_dialog_whose_parent_is_hidden_is_placed_from_the_origin() {
    use exact_core::style_ir::{Display, StylePropId as P, StyleValue as V};
    let (mut s, _) = generated::session(Seed::None, 0);
    let [around, dialog, ..] = with_dialog(&mut s);
    let x = |s: &exact_core::CoreSession| s.layout_output(dialog).unwrap().rect.x;
    assert_eq!(x(&s), -640);
    let hidden = generated::site(&[(P::DISPLAY, V::Display(Display::None))]);
    s.turn(|t| t.set_layout_style(around, hidden)).unwrap();
    assert_eq!(x(&s), 0);
    s.turn(|t| t.dialog_block(around, true)).unwrap();
    assert_eq!(x(&s), 0);
    s.turn(|t| t.set_layout_style(around, Default::default()))
        .unwrap();
    s.turn(|t| t.dialog_block(around, false)).unwrap();
    assert_eq!(x(&s), -640);
}

/// No box is laid out anew: only the box that the dialog's place is told from is gone.
#[test]
fn a_dialog_is_placed_from_the_origin_when_the_only_box_around_it_goes() {
    use exact_core::layout_seam::{Constraints, LayoutKind::*};
    use exact_core::style_ir::{StylePropId as P, StyleValue as V};
    for kind in [Dialog, Popover] {
        let (mut s, _) = generated::session(Seed::None, 0);
        let bounds = Constraints::new(320 * 64, 480 * 64);
        let (root, dialog) = s
            .turn(|t| {
                let inset = generated::site(&[(P::MARGIN_LEFT, V::Length(640))]);
                let root = t.layout_node("", None, Container, bounds, inset)?;
                let dialog = t.layout_node("", Some(root), kind, bounds, Default::default())?;
                Ok((root, dialog))
            })
            .unwrap();
        assert_eq!(s.layout_output(dialog).unwrap().rect.x, -640);
        s.turn(|t| t.remove(root)).unwrap();
        assert_eq!(s.layout_output(dialog).unwrap().rect.x, 0, "{kind:?}");
    }
}

#[test]
fn a_dialog_that_becomes_a_block_is_laid_out_in_its_place() {
    let (mut s, _) = generated::session(Seed::None, 0);
    let [_, dialog, after, _] = with_dialog(&mut s);
    s.turn(|t| t.dialog_block(dialog, false)).unwrap();
    let tall = generated::site(&[(
        exact_core::style_ir::StylePropId::HEIGHT,
        exact_core::style_ir::StyleValue::Length(640),
    )]);
    s.turn(|t| t.set_layout_style(dialog, tall)).unwrap();
    let y = |id| s.layout_output(id).unwrap().rect.y;
    assert_eq!([y(dialog), y(after)], [0, 640]);
}

#[test]
fn a_box_moved_with_its_dialog_stays_after_an_edit() {
    use exact_core::style_ir::{StylePropId as P, StyleValue as V};
    let (mut s, _) = generated::session(Seed::None, 0);
    let [_, dialog, after, inside] = with_dialog(&mut s);
    let height = |height| (P::HEIGHT, V::Length(height));
    let positioned = generated::site(&[(P::POSITION, V::Keyword(2)), height(1920)]);
    // An edit inside gives the dialog's box a layout of its own, which goes with its root.
    s.turn(|t| t.set_layout_style(inside, positioned)).unwrap();
    s.turn(|t| t.dialog_block(dialog, false)).unwrap();
    let taller = generated::site(&[height(2560)]);
    s.turn(|t| t.set_layout_style(after, taller)).unwrap();
    assert_eq!(s.layout_output(inside).unwrap().rect.height, 1920);
}

/// A turn makes a box a dialog and reads its layout. It is then refused and another turn does the
/// same in steps, or it makes the dialog a block again. The item in it, as wide as its content,
/// follows an edit after either.
///
/// `Turn::dialog_block`, which an app's `dialog` tag calls (`core-plan/src/field.rs`), gives the
/// box a new root. `CoreSession::turn` lays that out in one call (`LayoutDriver::flush_sync`) and
/// records nothing below it (LLP 1186.006 D2). `CoreSession::turn_async` lays out in steps
/// (`LayoutDriver::flush`) and records.
#[test]
fn an_item_of_a_dialog_opened_for_a_part_of_a_turn_follows_an_edit() {
    use exact_core::layout_seam::{Constraints, LayoutKind::Container};
    use exact_core::style_ir::{Display, StylePropId as P, StyleValue as V};
    use exact_core::{CoreFault, CoreSession};
    use std::future::Future;
    let bounds = |width| Constraints::new(width * 64, 480 * 64);
    let wide = |width: i32| generated::site(&[(P::WIDTH, V::Length(width * 64))]);
    let grid = || generated::site(&[(P::DISPLAY, V::Display(Display::Grid))]);
    for refused in [true, false] {
        let mut s = CoreSession::new(1);
        s.set_layout_factory(Some(exact_core_layout::driver_all_without_inline));
        let [page, dialog, item, leaf] = s
            .turn(|t| {
                let mut node =
                    |parent, style| t.layout_node("", parent, Container, bounds(600), style);
                let page = node(None, Default::default())?;
                let dialog = node(Some(page), Default::default())?;
                let item = node(Some(dialog), generated::site(&[(P::MARGIN_LEFT, V::Auto)]))?;
                let inner = node(Some(item), Default::default())?;
                Ok([page, dialog, item, node(Some(inner), wide(100))?])
            })
            .unwrap();
        let opened = s.turn(|t| {
            t.set_layout_style(dialog, grid())?;
            t.dialog_block(dialog, true)?;
            t.layout_rect(item)?;
            if refused {
                return Err(CoreFault::StepBudgetExceeded);
            }
            t.dialog_block(dialog, false)?;
            t.constrain_root(page, bounds(400))
        });
        assert_eq!(opened.is_err(), refused);
        if refused {
            let mut turn = core::pin::pin!(s.turn_async(async |t| {
                t.set_layout_style(dialog, grid())?;
                t.dialog_block(dialog, true)?;
                t.constrain_root(page, bounds(400))
            }));
            let mut cx = core::task::Context::from_waker(core::task::Waker::noop());
            while turn.as_mut().poll(&mut cx).is_pending() {}
        }
        let width = |s: &CoreSession| s.layout_output(item).unwrap().rect.width / 64;
        assert_eq!(width(&s), 100);
        s.turn(|t| t.set_layout_style(leaf, wide(50))).unwrap();
        assert_eq!(width(&s), 50, "refused={refused}");
    }
}

/// The positioned box above the absolute one places it past a static box, and the root places the
/// fixed box past them all. The boxes are Chromium's and Firefox's.
#[test]
fn a_fixed_box_in_an_absolute_one_is_placed_from_its_parent() {
    use exact_core::layout_seam::{Constraints, LayoutKind::Container};
    use exact_core::style_ir::{StylePropId as P, StyleValue as V};
    let (mut s, _) = generated::session(Seed::None, 0);
    let position = |keyword, more: &[_]| {
        let mut style = vec![(P::POSITION, V::Keyword(keyword))];
        style.extend_from_slice(more);
        generated::site(&style)
    };
    let boxes = s
        .turn(|t| {
            let bounds = Constraints::new(20480, 20480);
            let mut node = |parent, style| t.layout_node("", parent, Container, bounds, style);
            let root = node(None, Default::default())?;
            let relative = position(1, &[(P::PAD_TOP, V::Length(192))]);
            let relative = node(Some(root), relative)?;
            let between = node(Some(relative), Default::default())?;
            let absolute = node(Some(between), position(2, &[]))?;
            let fixed = node(Some(absolute), position(4, &[(P::HEIGHT, V::Length(256))]))?;
            Ok([between, absolute, fixed])
        })
        .unwrap();
    let tops = boxes.map(|slot| s.layout_output(slot).unwrap().rect.y);
    assert_eq!(tops, [192, 0, 0]);
}

/// The content of a right-to-left scroller is published moved right, as hosts scroll from the left.
/// A fixed box in it stands still with the page, and moves only with a box in or around the
/// scroller that contains it. A dialog or popover stands still in the window. A host adds up the
/// offsets of the boxes that each is written in.
#[test]
fn a_right_to_left_scroller_does_not_move_a_fixed_box_or_a_layer() {
    use exact_core::layout_seam::{Constraints, LayoutKind::*};
    use exact_core::style_ir::{Direction, StylePropId as P, StyleValue as V};
    let holds = (P::FIXED_CONTAINER, V::Keyword(1));
    let port = [
        (P::DIRECTION, V::Direction(Direction::Rtl)),
        (P::OVERFLOW_X, V::Keyword(3)),
        (P::WIDTH, V::Length(50 * 64)),
    ];
    let wide = |width| {
        generated::site(&[
            (P::WIDTH, V::Length(width * 64)),
            (P::HEIGHT, V::Length(64)),
        ])
    };
    // `s` is a scroller, `b` a box, `f` a fixed box, and a capital letter one that contains fixed
    // boxes. The last chain ends only if the work does not double with each fixed box.
    let many = "sf".repeat(30);
    for chain in [
        "s", "sb", "sbb", "ss", "bsbsb", "S", "Sb", "sB", "sBb", "Bs", "Bsb", "sSb", "Ssb", "sf",
        "fs", "sff", "fsf", "sfbsf", "fsfsfs", "Sf", "Sff", "Sbfbf", "sfSf", "Ssfsf", "sBff",
        "BsfSfsf", "sF", "sFf", "fsFsf", "SFsff", "fsbf", "sfsbf", "Sfsbfsbf", "sFsbfbf", &many,
    ] {
        let (mut session, _) = generated::session(Seed::None, 0);
        let bounds = Constraints::new(200 * 64, 200 * 64);
        let (boxes, contents, layers) = session
            .turn(|t| {
                let mut node = |parent, kind, style| t.layout_node("", parent, kind, bounds, style);
                let mut boxes = vec![node(None, Container, Default::default())?];
                let mut contents = vec![];
                for letter in chain.chars() {
                    let scrolls = letter.eq_ignore_ascii_case(&'s');
                    let mut style = if scrolls { port.to_vec() } else { vec![] };
                    style.extend(letter.is_uppercase().then_some(holds));
                    if letter.eq_ignore_ascii_case(&'f') {
                        style.extend([(P::POSITION, V::Keyword(4)), (P::LEFT, V::Length(1280))]);
                    }
                    let kind = if scrolls { Scroll } else { Container };
                    let next = node(boxes.last().copied(), kind, generated::site(&style))?;
                    boxes.push(next);
                    if scrolls {
                        contents.push(node(Some(next), Container, wide(150))?);
                    }
                }
                let layer = [(P::POSITION, V::Keyword(2)), (P::LEFT, V::Length(640))];
                let mut layers = vec![];
                for kind in [Popover, Dialog] {
                    layers.push(node(boxes.last().copied(), kind, generated::site(&layer))?);
                }
                let fixed = [(P::POSITION, V::Keyword(4)), (P::LEFT, V::Length(640))];
                boxes.push(node(
                    boxes.last().copied(),
                    Container,
                    generated::site(&fixed),
                )?);
                Ok((boxes, contents, layers))
            })
            .unwrap();
        for width in [150, 250, 20] {
            let edit = |t: &mut exact_core::Turn| {
                contents
                    .iter()
                    .try_for_each(|&content| t.set_layout_style(content, wide(width)))
            };
            session.turn(edit).unwrap();
            let left = |slot| session.layout_output(slot).unwrap().rect.x / 64;
            let place = |boxes: &[_]| boxes.iter().map(|&slot| left(slot)).sum::<i32>();
            let holder = chain.rfind(char::is_uppercase).map_or(0, |at| at + 1);
            let scrolled = chain[..holder].ends_with('S');
            let travel = if scrolled { (width - 50).max(0) } else { 0 };
            let expected = place(&boxes[..=holder]) + travel + 10;
            assert_eq!(place(&boxes), expected, "{chain}, {width}px of content");
            for &layer in &layers {
                let at = place(&boxes[..boxes.len() - 1]) + left(layer);
                assert_eq!(at, 10, "layer in {chain}, {width}px of content");
            }
        }
    }
}

/// A style can change what moves a box in a right-to-left scroller and leave the layout as it is.
/// The boxes are then published again, where a fresh tree has them.
#[test]
fn a_style_that_moves_only_published_boxes_publishes_them() {
    use exact_core::layout_seam::{Constraints, LayoutKind::*};
    use exact_core::style_ir::{Direction, StylePropId as P, StyleValue as V};
    let position = |value| (P::POSITION, V::Keyword(value));
    let rtl = |yes| {
        (
            P::DIRECTION,
            V::Direction(if yes { Direction::Rtl } else { Direction::Ltr }),
        )
    };
    let holds = (P::FIXED_CONTAINER, V::Keyword(1));
    let overflow = |value| (P::OVERFLOW_X, V::Keyword(value));
    let [width, left] = [P::WIDTH, P::LEFT].map(|side| move |px| (side, V::Length(px * 64)));
    // A box without a height does not reach out of the scroller.
    let high = (P::HEIGHT, V::Length(640));
    let port = [width(50), overflow(3), rtl(true)];
    let [fixed, absolute] = [4, 2].map(position);
    let column = [
        (P::DISPLAY, V::Display(exact_core::style_ir::Display::Flex)),
        (
            P::FLEX_DIRECTION,
            V::FlexDirection(exact_core::style_ir::FlexDirection::Column),
        ),
        width(50),
        overflow(3),
    ];
    let back = |wrap| [&column[..], &[(P::WRAP, V::Keyword(wrap))]].concat();
    // A scroller, its content, a box beside the content, a box in that and one in the last. The
    // scroller is the page itself or stands in it.
    let page = [
        port.to_vec(),
        vec![width(150), high],
        vec![],
        vec![fixed],
        vec![fixed],
    ];
    let with = |at: usize, style: Vec<_>| {
        let mut page = page.clone();
        page[at] = style;
        page
    };
    // Two boxes reach out of the scroller as far to the left as to the right.
    let held = vec![fixed, left(10)];
    let away = |yes| {
        let port = vec![width(50), overflow(3), rtl(yes), position(1)];
        let [before, after] = [-100, 50].map(|x| vec![absolute, left(x), width(100), high]);
        [port, before, after, held.clone(), held.clone()]
    };
    // The content reaches out of a box that can clip it.
    let sticking = |clip| {
        let around = vec![width(50), high, overflow(clip)];
        [
            port.to_vec(),
            vec![],
            around,
            vec![width(150), high],
            held.clone(),
        ]
    };
    let inside = |style, last| {
        [&with(3, style)[..4], &[vec![last]]]
            .concat()
            .try_into()
            .unwrap()
    };
    let start = |page: &[Vec<(P, V)>; 5], inside: bool| {
        let (mut session, _) = generated::session(Seed::None, 0);
        let bounds = Constraints::new(200 * 64, 200 * 64);
        let boxes = session
            .turn(|t| {
                let mut node = |parent, kind, style: &[_]| {
                    t.layout_node("", parent, kind, bounds, generated::site(style))
                };
                let root = inside.then(|| node(None, Container, &[])).transpose()?;
                let port = node(root, Scroll, &page[0])?;
                let content = node(Some(port), Container, &page[1])?;
                let beside = node(Some(port), Container, &page[2])?;
                let inner = node(Some(beside), Container, &page[3])?;
                Ok([
                    port,
                    content,
                    beside,
                    inner,
                    node(Some(inner), Container, &page[4])?,
                ])
            })
            .unwrap();
        (session, boxes)
    };
    let changes = [
        ("position", page.clone(), with(3, vec![absolute])),
        (
            "position beside",
            with(2, vec![fixed]),
            with(2, vec![absolute]),
        ),
        ("position inside", with(3, vec![]), inside(vec![], absolute)),
        (
            "direction",
            page.clone(),
            with(0, vec![width(50), overflow(3), rtl(false)]),
        ),
        (
            "overflow",
            page.clone(),
            with(0, vec![width(50), overflow(1), rtl(true)]),
        ),
        ("transform", page.clone(), with(2, vec![holds])),
        (
            "transform inside",
            with(3, vec![]),
            inside(vec![holds], fixed),
        ),
        (
            "transform around",
            page.clone(),
            with(0, [&port[..], &[holds]].concat()),
        ),
        ("wrap", with(0, back(1)), with(0, back(2))),
        ("direction, no box moves", away(true), away(false)),
        ("clip, no box moves", sticking(0), sticking(4)),
    ];
    let rects = |session: &exact_core::CoreSession, boxes: [exact_core::SlotId; 5]| {
        boxes.map(|slot| session.layout_output(slot).unwrap().rect)
    };
    for (name, one, other) in &changes {
        for (from, to, inside) in [
            (one, other, false),
            (other, one, false),
            (one, other, true),
            (other, one, true),
        ] {
            let (mut session, boxes) = start(from, inside);
            let old = rects(&session, boxes);
            session
                .turn(|t| {
                    let mut pairs = boxes.iter().zip(from.iter().zip(to));
                    // Setting a style publishes some boxes again even where it is the same.
                    pairs.try_for_each(|(&slot, (old, new))| match old == new {
                        true => Ok(()),
                        false => t.set_layout_style(slot, generated::site(new)),
                    })
                })
                .unwrap();
            let (fresh, same) = start(to, inside);
            let new = rects(&fresh, same);
            assert_ne!(old, new, "{name} moves a box, in a page: {inside}");
            assert_eq!(rects(&session, boxes), new, "{name}, in a page: {inside}");
        }
    }
}

/// A changed box that is not laid out alone has the box that asked it laid out again. A turn
/// that made a dialog of a box, or removed the one around it, gave it another to ask it. For a
/// positioned box that is its containing block, which may be further up than its parent.
#[test]
fn a_box_with_a_new_root_follows_an_edit_after_a_read() {
    use exact_core::layout_seam::{Constraints, LayoutKind::Container};
    use exact_core::style_ir::{StylePropId as P, StyleValue as V};
    use exact_core::{CoreFault, CoreSession, Turn};
    use std::future::Future;
    fn turn(
        s: &mut CoreSession,
        polled: bool,
        edit: impl FnOnce(&mut Turn) -> Result<(), CoreFault>,
    ) {
        if !polled {
            return s.turn(edit).unwrap();
        }
        let mut turn = core::pin::pin!(s.turn_async(async |t| edit(t)));
        let mut cx = core::task::Context::from_waker(core::task::Waker::noop());
        while turn.as_mut().poll(&mut cx).is_pending() {}
    }
    let bounds = Constraints::new(600 * 64, 480 * 64);
    let style = |positioned: bool, height: i32| {
        let position = V::Keyword(if positioned { 2 } else { 0 });
        generated::site(&[(P::POSITION, position), (P::HEIGHT, V::Length(height * 64))])
    };
    let mut missed = Vec::new();
    for case in 0..16 {
        let [polled, removed, outer, inner] = [1, 2, 4, 8].map(|bit| case & bit != 0);
        let mut s = CoreSession::new(1);
        s.set_layout_factory(Some(exact_core_layout::driver_all_without_inline));
        let mut boxes = Vec::new();
        turn(&mut s, polled, |t| {
            for positioned in [false, false, outer, inner] {
                let parent = boxes.last().copied();
                let style = style(positioned, 20);
                boxes.push(t.layout_node("", parent, Container, bounds, style)?);
            }
            Ok(())
        });
        let [page, body, dialog, item] = boxes[..] else {
            unreachable!()
        };
        turn(&mut s, polled, |t| {
            if removed {
                t.remove(page)?;
                t.remove(body)?;
            } else {
                t.dialog_block(dialog, true)?;
            }
            t.layout_rect(item)?;
            t.set_layout_style(item, style(inner, 40))
        });
        let height = s.layout_output(item).unwrap().rect.height / 64;
        if height != 40 {
            missed.push((height, polled, removed, outer, inner));
        }
    }
    assert!(missed.is_empty(), "{missed:?}");
}

/// The popup is as wide as the content of a label in its flow.
#[test]
fn a_popup_follows_a_label_that_was_fixed() {
    label_that_was_fixed(0, 120);
}

/// An absolute label gives its popup no width.
#[test]
fn a_label_that_was_fixed_and_is_absolute_follows_its_content() {
    label_that_was_fixed(2, 0);
}

/// A label in a popup turns from `position: fixed` to the position `to`, and its content gets
/// narrower in the next turn, or in the same one after a read.
fn label_that_was_fixed(to: u16, popup_width: i32) {
    use exact_core::layout_seam::{Constraints, LayoutKind::Container};
    use exact_core::style_ir::{Display, StylePropId as P, StyleValue as V};
    let position = |keyword| (P::POSITION, V::Keyword(keyword));
    let wide = |width: i32| {
        [
            (P::WIDTH, V::Length(width * 64)),
            (P::HEIGHT, V::Length(1024)),
        ]
    };
    for read in [false, true] {
        let mut s = exact_core::CoreSession::new(1);
        s.set_layout_factory(Some(exact_core_layout::driver_all_without_inline));
        let [popup, label, content] = s
            .turn(|t| {
                let bounds = Constraints::new(19200, 30720);
                let mut node = |parent, style: &[_]| {
                    t.layout_node("", parent, Container, bounds, generated::site(style))
                };
                let page = node(None, &[position(1)])?;
                // The fast path leaves this box's margin, and so the page, to the general solver.
                let centered = node(Some(page), &[position(2), (P::MARGIN_RIGHT, V::Auto)])?;
                node(Some(centered), &wide(60))?;
                let row = node(Some(page), &[(P::DISPLAY, V::Display(Display::Flex))])?;
                let above = (P::MARGIN_TOP, V::Length(-192));
                let item = node(Some(row), &[position(1), above])?;
                let popup = node(Some(item), &[position(2)])?;
                let label = node(Some(popup), &[position(4)])?;
                Ok([popup, label, node(Some(label), &wide(200))?])
            })
            .unwrap();
        s.turn(|t| {
            t.set_layout_style(label, generated::site(&[position(to)]))?;
            if read {
                t.layout_rect(popup)?;
                t.set_layout_style(content, generated::site(&wide(120)))?;
            }
            Ok(())
        })
        .unwrap();
        s.turn(|t| t.set_layout_style(content, generated::site(&wide(120))))
            .unwrap();
        let widths = [popup, label].map(|id| s.layout_output(id).unwrap().rect.width / 64);
        assert_eq!(widths, [popup_width, 120], "after a read: {read}");
    }
}

/// Metadata has no box, and what it holds has none, under any parent and as a root. It keeps
/// none when the box around it goes, which leaves its children without a parent, nor when a
/// caption around it leaves its button and becomes a box itself.
#[test]
fn metadata_gets_no_box_when_the_box_around_it_goes() {
    use exact_core::layout_seam::{Constraints, LayoutKind::*};
    use exact_core::style_ir::{StylePropId as P, StyleValue as V};
    for around in [
        &[Container][..],
        &[Button, Container],
        &[Container, Container],
    ] {
        for late in [false, true] {
            let (mut s, _) = generated::session(Seed::None, 0);
            let sized = || generated::site(&[(P::WIDTH, V::Length(1920))]);
            let bounds = Constraints::new(20480, 20480);
            let (boxes, metadata) = s
                .turn(|t| {
                    let mut boxes = Vec::new();
                    for &kind in around {
                        let parent = boxes.last().copied();
                        boxes.push(t.layout_node("", parent, kind, bounds, sized())?);
                    }
                    let parent = boxes.last().copied();
                    let metadata = t.layout_node("", parent, Metadata, bounds, sized())?;
                    Ok((boxes, metadata))
                })
                .unwrap();
            let dialog = |s: &mut exact_core::CoreSession| {
                s.turn(|t| t.layout_node("a", Some(metadata), Dialog, bounds, sized()))
                    .unwrap()
            };
            let early = (!late).then(|| dialog(&mut s));
            for id in boxes {
                s.turn(|t| t.remove(id)).unwrap();
            }
            let dialog = early.unwrap_or_else(|| dialog(&mut s));
            let layout = s.reader().get(dialog).unwrap().layout.unwrap();
            assert_eq!(layout.rect, Default::default(), "{around:?}, late: {late}");
            // The box is gone from the tables: a style and a removal find nothing of it.
            s.turn(|t| t.set_layout_style(dialog, Default::default()))
                .unwrap();
            s.turn(|t| t.remove(metadata)).unwrap();
            s.turn(|t| t.remove(dialog)).unwrap();
        }
    }
}

/// A turn can read the layout while a box is inline flex and then give it another display. Only
/// the driver that a plan with `inline-flex` links lays out the state between.
#[test]
fn a_box_read_while_it_is_inline_flex_is_laid_out_as_a_fresh_one() {
    use exact_core::layout_seam::{Constraints, LayoutKind::*};
    use exact_core::style_ir::{Display, FlexDirection, StylePropId as P, StyleValue as V};
    let inline = || generated::site(&[(P::DISPLAY, V::Display(Display::InlineFlex))]);
    let column = || {
        generated::site(&[
            (P::DISPLAY, V::Display(Display::Flex)),
            (P::FLEX_DIRECTION, V::FlexDirection(FlexDirection::Column)),
        ])
    };
    let bounds = Constraints::new(320 * 64, 480 * 64);
    let mounted = |draw, style| {
        let (mut s, _) = generated::session_of(draw, Seed::None, 0);
        let boxes = s.turn(|t| {
            let root = t.layout_node("", None, Container, bounds, Default::default())?;
            let inner = t.layout_node("", Some(root), Container, bounds, style)?;
            let text = t.layout_node("Row", Some(inner), Text, bounds, Default::default())?;
            Ok([root, inner, text])
        });
        (s, boxes.unwrap())
    };
    let rects = |s: &exact_core::CoreSession, boxes: [exact_core::SlotId; 3]| {
        boxes.map(|id| s.layout_output(id).unwrap().rect)
    };
    let (mut s, boxes) = mounted(Draw::Lines, Default::default());
    let mut between = 0;
    s.turn(|t| {
        t.set_layout_style(boxes[1], inline())?;
        between = t.layout_rect(boxes[1])?.width;
        t.set_layout_style(boxes[1], column())
    })
    .unwrap();
    let (fresh, fresh_boxes) = mounted(Draw::Lines, column());
    assert_eq!(rects(&s, boxes), rects(&fresh, fresh_boxes));
    let full = s.layout_output(boxes[1]).unwrap().rect.width;
    assert!(0 < between && between < full, "{between} in {full}");

    let (mut plain, boxes) = mounted(Draw::Boxes, Default::default());
    let refused = plain.turn(|t| {
        t.set_layout_style(boxes[1], inline())?;
        t.layout_rect(boxes[1])?;
        t.set_layout_style(boxes[1], column())
    });
    assert!(refused.is_err(), "the other drivers have no lines");
}
