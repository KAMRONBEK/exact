//! A refused layout without memory for the box that was refused.
use super::refuse;
use exact_core::{
    layout_seam::{Constraints, LayoutKind},
    style_ir::{FlexDirection, StyleOperand, StylePropId, StyleSite, StyleValue},
    CoreFault, CoreSession, CoreVerdict, RefusalCause, SlotId,
};

fn turn_to(
    s: &mut CoreSession,
    scroller: SlotId,
    direction: FlexDirection,
) -> Result<(), CoreVerdict> {
    let direction = Some(StyleOperand::Value(StyleValue::FlexDirection(direction)));
    s.turn(|t| t.set_style_value(scroller, StylePropId::FLEX_DIRECTION, direction))
}

#[test]
fn a_layout_is_refused_without_the_name_of_a_box_that_cannot_be_kept() {
    let mut s = CoreSession::new(1);
    s.set_layout_driver(Some(exact_core_layout::driver_all_without_inline()));
    let space = Constraints::new(6400, 6400);
    let scroller = s
        .turn(|t| t.layout_node("", None, LayoutKind::Scroll, space, StyleSite::default()))
        .unwrap();
    // A scroller cannot itself be a reversed row.
    let refused = turn_to(&mut s, scroller, FlexDirection::RowReverse);
    assert!(matches!(
        refused,
        Err(CoreVerdict::Refused(RefusalCause::Fault(
            CoreFault::LayoutRefused(_)
        )))
    ));
    let kept = s.refused_box.as_deref().expect("the refused box is named");
    let [((named, ..), _)] = kept;
    assert_eq!(*named, scroller);

    let bytes = size_of_val(kept);
    // The refused turn leaves the layout unsettled, and settling asks for boxes of any size.
    s.turn(|_| Ok(())).unwrap();
    let (again, denied) = refuse(bytes, 0, || {
        turn_to(&mut s, scroller, FlexDirection::RowReverse)
    });
    assert!(denied, "no request of {bytes} bytes");
    assert_eq!(again, refused);
    assert!(s.refused_box.is_none());
    turn_to(&mut s, scroller, FlexDirection::Column).unwrap();
}
