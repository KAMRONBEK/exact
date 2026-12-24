use super::*;

#[test]
fn seeded_buttons_follow_the_right_edge_and_leave_no_inset_in_full_screen() {
    let caption = Caption::default();
    caption.reserve(140, 32);
    assert_eq!(caption.bounds(640), (500, 32));
    assert_eq!(caption.bounds(720), (580, 32));
    assert_eq!(caption.bounds(120), (0, 32));
    caption.reserve(0, 0);
    assert_eq!(caption.bounds(720), (720, 0));
}

#[test]
fn seeded_caption_follows_the_scaled_page_unless_windows_supplies_the_colour() {
    let caption = Caption::default();
    caption.reserve(2, 1);
    let page = 0xff10_1820;
    let mut frame = display::Frame {
        width: 4,
        height: 1,
        pixels: vec![page, page, page, 0xff00_ff00],
    };
    assert_eq!(caption.tint(&frame, 8), page);
    frame.pixels[2] = 0x8008_0c10;
    assert_eq!(caption.tint(&frame, 8), 0);
    frame.pixels[2] = page;
    frame.pixels[0] = 0;
    assert_eq!(caption.tint(&frame, 8), page, "only a corner is clear");
    assert!(caption.extend(Some((2, 3)), Some(1), |_| true));
    assert_eq!(caption.tint(&frame, 8), 0);
    frame.pixels[0] = page;
    frame.pixels[1] = 0;
    assert_eq!(caption.tint(&frame, 8), page);
    frame.pixels = vec![page];
    assert_eq!(caption.tint(&frame, 8), page);
}

#[test]
fn seeded_the_first_light_caption_replaces_the_dark_preview_once() {
    for high in [false, true] {
        let caption = Caption::default();
        let mut shown = Vec::new();
        for change in [Change::Contrast(high), Change::Dark(false), Change::Page(0)] {
            caption.update(change, |color, dark| shown.push((color, dark)));
        }
        assert_eq!(shown, [(None, false)]);
    }
}

#[test]
fn seeded_a_narrow_caption_has_no_page_sample_and_recovers_its_width() {
    let caption = Caption::default();
    caption.reserve(150, 32);
    let frame = display::Frame::new(1, 1, 0xffffffff);
    for width in [150, 120, 70, 0] {
        assert_eq!(caption.bounds(width), (0, 32));
        assert_eq!(caption.tint(&frame, width as u32), 0);
    }
    assert_eq!(caption.bounds(710), (560, 32));
    assert_eq!(caption.tint(&frame, 710), 0xffffffff);
}

#[test]
fn seeded_activation_restores_both_margins_after_full_screen() {
    let caption = Caption::default();
    let mut applied = Vec::new();
    let mut extend = |request, height| {
        assert!(caption.extend(request, height, |margins| {
            applied.push(margins);
            true
        }));
    };
    extend(Some((120, 50)), Some(32));
    extend(None, None);
    assert!(!caption.extend(Some((1, 2)), Some(32), |_| false));
    extend(None, Some(32));
    extend(None, Some(64));
    assert_eq!(applied, [(120, 50), (0, 0), (120, 50), (120, 64)]);
}

#[test]
fn seeded_contrast_and_scheme_changes_update_the_frame_without_a_blit() {
    use Change::*;
    let caption = Caption::default();
    let mut shown = Vec::new();
    let page = Page(0xff10_2030);
    for change in [
        page,
        page,
        Contrast(true),
        Contrast(false),
        Page(0),
        Dark(true),
        Page(0xffff_ffff),
        Page(0),
        Dark(false),
    ] {
        caption.update(change, |color, dark| shown.push((color, dark)));
    }
    assert_eq!(
        shown,
        [
            (Some(0x302010), true),
            (None, false),
            (Some(0x302010), true),
            (None, false),
            (None, true),
            (Some(0xffffff), false),
            (None, true),
            (None, false),
        ]
    );
}
