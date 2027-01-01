//! Images that take a size from the box around them.
use super::images::{loaded, UNLOADED};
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
