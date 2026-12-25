use super::*;
use exact_core::layout_seam::{LayoutDelta, LayoutDriver, TextSource};

/// A native bar that shows a header takes it out of its column, and a refused turn puts it back.
/// A page that another page covers leaves in the same way.
/// A fixed box between two others is no neighbor of theirs.
#[test]
fn a_covered_box_leaves_no_distance() {
    let mut driver = crate::driver_all_without_inline();
    let [column, header, button, fixed] = [1, 2, 3, 4].map(SlotId::initial);
    let flush = |driver: &mut Box<dyn LayoutDriver>, tops: &mut BTreeMap<SlotId, i32>| {
        let mut emit = |delta: LayoutDelta| {
            tops.insert(delta.id, delta.rect.y);
            Ok(())
        };
        driver
            .flush_sync(&TextSource::default(), &mut emit)
            .unwrap();
    };
    let space = Constraints::new(300 * 64, 400 * 64);
    let [mut spaced, mut tall] = [ComputedStyle::default(), ComputedStyle::default()];
    spaced.display = exact_core::style_ir::Display::Flex;
    spaced.flex_direction = FlexDirection::Column;
    spaced.gap = [StyleValue::SYSTEM_GAP; 2];
    tall.height = StyleValue::Length(20 * 64);
    let mut tops = BTreeMap::new();
    driver.begin();
    for (id, parent, kind, style, space) in [
        (column, None, LayoutKind::Container, &spaced, Some(space)),
        (
            header,
            Some(column),
            LayoutKind::Text,
            &Default::default(),
            None,
        ),
        (button, Some(column), LayoutKind::Container, &tall, None),
    ] {
        driver.mount(id, parent, kind, style, "", space).unwrap();
    }
    flush(&mut driver, &mut tops);
    while !driver.commit() {}
    let below = tops[&button];
    assert!(below > 0);
    tall.position = 4;
    driver.begin();
    driver
        .mount(fixed, Some(column), LayoutKind::Container, &tall, "", None)
        .unwrap();
    driver.place_before(fixed, column, Some(button)).unwrap();
    flush(&mut driver, &mut tops);
    while !driver.commit() {}
    assert_eq!(tops[&button], below);
    for held in [false, true] {
        let leave = |driver: &mut Box<dyn LayoutDriver>, out| {
            if held {
                driver.set_aside(header, out).unwrap();
            } else {
                driver.set_covered(header, out).unwrap();
            }
        };
        for refused in [true, false] {
            driver.begin();
            leave(&mut driver, true);
            flush(&mut driver, &mut tops);
            assert_eq!(tops[&button], 0, "held {held}");
            if refused {
                while driver.rollback().is_none() {}
            } else {
                while !driver.commit() {}
            }
        }
        driver.begin();
        leave(&mut driver, false);
        flush(&mut driver, &mut tops);
        while !driver.commit() {}
        assert_eq!(tops[&button], below, "held {held}");
    }
}
