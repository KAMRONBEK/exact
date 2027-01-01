//! Underlines at a distance of the app's own.
use super::Window;

fn shows_green(window: &Window) -> bool {
    let (width, height) = (super::SIZE.0 as usize, super::SIZE.1 as usize);
    let mut all = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
    all.any(|(x, y)| {
        let [_, r, g, b] = window.pixel(x, y).to_be_bytes();
        g > r.max(b).saturating_add(60)
    })
}

#[test]
fn an_underline_shows_where_its_letters_are_far_outside_the_clip() {
    let page = |offset: &str| {
        format!(
            r##"component App:
  view:
    column width=320 height=240 background-color="#ffffff":
      column position="relative" overflow="hidden" width=300 height=100:
        text "HHHHH" position="absolute" top=-80 left=10 font-size=20 text-decoration="underline #00ff00" text-underline-offset="{offset}"
"##
        )
    };
    assert!(!shows_green(&Window::open(&page("2px"), 120)));
    assert!(shows_green(&Window::open(&page("90px"), 120)));
}
