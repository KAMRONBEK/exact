//! Pull to refresh in a real window. The tests press real keys and turn a real wheel. An X server
//! without devices sends no touch and no touchpad, so the tests emit GTK's signals of those.
use super::*;
use crate::desktop::{
    layers::tests::{in_window, xdotool, Hand},
    scroll::keyed_tests::{port_of, press},
};
use scroll::wheel::controller;
use std::time::Duration;

const PAGE: &str = r##"component App
  state asked = 0
  state busy = false
  state work = false
  action reload
    asked = asked + 1
    busy = work
  action finish
    busy = false
  action start
    busy = true
  action hold
    work = true
  view
    column width=390 height=400
      text `Asked ${asked}`
      button "Finish" press=finish
      button "Start" press=start
      button "Hold" press=hold
      input aria-label="Above" value="" id="above"
      scroll height=200 flex-shrink=0 refresh=reload refreshing=busy
        for n in range(20) key=n
          button press=finish height=30
            text `Row ${n}`
      scroll height=60 flex-shrink=0
        text "Plain"
"##;

struct Page {
    hand: Hand,
    port: ScrolledWindow,
}

impl Page {
    async fn opened() -> Self {
        let hand = Hand::opened("Row 0").await;
        let port = port_of(&hand, "Row 0");
        let axis = port.vadjustment();
        hand.eventually(|_| axis.upper() > axis.page_size() + 300.)
            .await;
        Self { hand, port }
    }

    fn pull(&self) -> Rc<Pull> {
        scroll::pull_of(&self.port).unwrap()
    }

    /// How much of the spinner shows, and where its middle is in the port.
    fn sign(&self) -> Option<(f64, f32)> {
        let spinner = &self.pull().spinner;
        let bounds = spinner.compute_bounds(&self.port)?;
        spinner
            .is_visible()
            .then(|| (spinner.opacity(), bounds.y() + bounds.height() / 2.))
    }

    async fn asked(&self, times: u32) {
        rest().await;
        self.hand.shows(&format!("Asked {times}")).await;
    }

    /// The signals of GTK for a finger that goes down on the port and moves to each height.
    fn finger(&self, heights: &[f64]) -> GestureDrag {
        let mut all = drags(&self.port).into_iter();
        let drag = all.find(|d| d.name().as_deref() == Some("refresh"));
        let drag = drag.expect("a refresh gesture on the scroller");
        drag.emit_by_name::<()>("drag-begin", &[&50_f64, &50_f64]);
        for y in heights {
            drag.emit_by_name::<()>("drag-update", &[&0_f64, y]);
        }
        drag
    }
}

/// Longer than the spinner waits for the app.
async fn rest() {
    glib::timeout_future(Duration::from_millis(200)).await;
}

fn lift(drag: &GestureDrag) {
    drag.emit_by_name::<()>("drag-end", &[&0_f64, &0_f64]);
}

fn run(name: &str, test: impl std::future::Future<Output = ()> + 'static) {
    run_page(name, PAGE, test);
}

fn run_page(name: &str, page: &str, test: impl std::future::Future<Output = ()> + 'static) {
    let name = format!("refresh::tests::{name}");
    in_window(&name, contract::compile(page).unwrap(), test);
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_finger_pulls_the_spinner_and_refreshes_once_when_it_lifts() {
    run(
        "a_finger_pulls_the_spinner_and_refreshes_once_when_it_lifts",
        async {
            let page = Page::opened().await;
            assert_eq!(page.sign(), None);
            lift(&page.finger(&[20., 60., 127.]));
            page.asked(0).await;
            let drag = page.finger(&[20., 64.]);
            rest().await;
            let (opacity, middle) = page.sign().unwrap();
            assert!(
                (opacity - 0.5).abs() < 0.01 && middle > 0. && middle < 18.,
                "{opacity} {middle}"
            );
            drag.emit_by_name::<()>("drag-update", &[&0_f64, &128_f64]);
            rest().await;
            let (opacity, middle) = page.sign().unwrap();
            assert!(
                opacity == 1. && (middle - 30.).abs() <= 1.,
                "{opacity} {middle}"
            );
            page.hand.shows("Asked 0").await;
            lift(&drag);
            page.asked(1).await;
            assert_eq!(page.sign(), None);
            lift(&page.finger(&[4., 8., 12., 128.]));
            page.asked(2).await;
            // Back above the place where the pull began, and sideways.
            lift(&page.finger(&[200., -10., 60.]));
            let aside = page.finger(&[]);
            aside.emit_by_name::<()>("drag-update", &[&90_f64, &60_f64]);
            assert_eq!(page.sign(), None);
            lift(&aside);
            // GTK cancels a pull when something else takes the finger.
            let taken = page.finger(&[200.]);
            taken.emit_by_name::<()>("cancel", &[&None::<gdk::EventSequence>]);
            lift(&taken);
            // A scroller that is not at its top scrolls.
            page.port.vadjustment().set_value(5.);
            lift(&page.finger(&[200.]));
            page.asked(2).await;
            page.hand.0.close();
        },
    );
}

fn touchpad() -> Step {
    Step {
        unit: gdk::ScrollUnit::Surface,
        smooth: true,
        at: (100., 50.),
        time: 0,
        modifiers: gdk::ModifierType::empty(),
        touchpad: true,
    }
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_touchpad_refreshes_and_a_wheel_does_not() {
    run("a_touchpad_refreshes_and_a_wheel_does_not", async {
        let page = Page::opened().await;
        let step = Rc::new(Cell::new(touchpad()));
        let (read, under) = (step.clone(), page.port.clone());
        let pad = controller(move |_| Some((read.get(), vec![under.clone()])));
        let swipe = |turns: &[f64]| {
            pad.emit_by_name::<()>("scroll-begin", &[]);
            for by in turns {
                pad.emit_by_name::<bool>("scroll", &[&0_f64, by]);
            }
            let sign = page.pull().part();
            pad.emit_by_name::<()>("scroll-end", &[]);
            sign
        };
        assert_eq!(swipe(&[-60., -60.]), Some(120. / 128.));
        page.asked(0).await;
        assert_eq!(swipe(&[-60., -60., -60.]), Some(1.));
        page.asked(1).await;
        // A swipe that first moved the other way, or began below the top, does not pull.
        assert_eq!(swipe(&[10., -100., -100.]), None);
        page.port.vadjustment().set_value(40.);
        pad.emit_by_name::<()>("scroll-begin", &[]);
        pad.emit_by_name::<bool>("scroll", &[&0_f64, &-40_f64]);
        page.port.vadjustment().set_value(0.);
        for _ in 0..5 {
            pad.emit_by_name::<bool>("scroll", &[&0_f64, &-60_f64]);
        }
        pad.emit_by_name::<()>("scroll-end", &[]);
        step.set(Step {
            touchpad: false,
            ..step.get()
        });
        assert_eq!(swipe(&[-200., -200.]), None);
        // The same with a real wheel.
        let wheel = ["click", "--repeat", "20", "--delay", "8", "4"];
        page.hand.over(page.port.upcast_ref(), 0.5, &wheel).await;
        page.asked(1).await;
        page.hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn the_spinner_stays_while_the_app_refreshes_and_a_second_pull_does_nothing() {
    run(
        "the_spinner_stays_while_the_app_refreshes_and_a_second_pull_does_nothing",
        async {
            let page = Page::opened().await;
            press(&page.hand, "Hold");
            rest().await;
            lift(&page.finger(&[200.]));
            page.asked(1).await;
            page.hand.eventually(|_| page.pull().state.get().busy).await;
            assert_eq!(page.sign().unwrap().0, 1.);
            lift(&page.finger(&[200.]));
            page.asked(1).await;
            // It stays at the top of the port over the rows that scroll.
            page.port.vadjustment().set_value(100.);
            rest().await;
            assert!((page.sign().unwrap().1 - 30.).abs() <= 1.);
            press(&page.hand, "Finish");
            page.hand.eventually(|_| page.sign().is_none()).await;
            // The app can show it without a pull.
            press(&page.hand, "Start");
            page.hand.eventually(|_| page.sign().is_some()).await;
            page.hand.0.close();
        },
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn f5_refreshes_from_inside_the_scroller_or_without_a_focus() {
    run(
        "f5_refreshes_from_inside_the_scroller_or_without_a_focus",
        async {
            let page = Page::opened().await;
            page.hand.key("F5").await;
            page.asked(1).await;
            page.hand.click("1", "Row 2").await;
            page.hand.key("F5").await;
            page.asked(2).await;
            page.hand.key("shift+F5").await;
            // The repeats of a key that is held are one press.
            xdotool(&["keydown", "F5"]).await;
            glib::timeout_future(Duration::from_millis(900)).await;
            xdotool(&["keyup", "F5"]).await;
            page.asked(3).await;
            // The focus is somewhere else.
            page.hand.click("1", "Finish").await;
            page.hand.key("F5").await;
            page.asked(3).await;
            page.hand.0.close();
        },
    );
}

/// The outer scroller hears `outer`, and a scroller in it `inner`. The app adds `more` to the view.
fn nested(more: &str) -> String {
    format!(
        r#"component App
  state heard = ""
  action outer
    heard = `${{heard}} outer`
  action inner
    heard = `${{heard}} inner`
  action own
    heard = `${{heard}} own`
  action key(k: string)
    if k == "F5"
      heard = `${{heard}} key`
      preventDefault()
  view
    column width=390 height=400{more}
      text `Heard${{heard}}`
      scroll height=300 refresh=outer
        scroll height=80 flex-shrink=0 refresh=inner
          for n in range(9) key=n
            text `Inner ${{n}}` height=30
        scroll height=80 flex-shrink=0
          for n in range(9) key=n
            text `Plain ${{n}}` height=30
        column height=900 flex-shrink=0
"#
    )
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_pull_goes_to_the_innermost_scroller_that_is_at_its_top() {
    run_page(
        "a_pull_goes_to_the_innermost_scroller_that_is_at_its_top",
        &nested(""),
        async {
            let hand = Hand::opened("Inner 0").await;
            let plain = port_of(&hand, "Plain 0");
            let ports = [port_of(&hand, "Inner 0"), plain.clone()];
            let outer = plain.parent().unwrap();
            let outer = outer.ancestor(ScrolledWindow::static_type()).unwrap();
            let outer = outer.downcast::<ScrolledWindow>().unwrap();
            hand.eventually(|_| plain.vadjustment().upper() > 200.)
                .await;
            let owner = |port: &ScrolledWindow| {
                let pull = pulled(&ports_around(port.upcast_ref()))?;
                pull.port.upgrade()
            };
            assert_eq!(owner(&ports[0]).as_ref(), Some(&ports[0]));
            assert_eq!(owner(&ports[1]).as_ref(), Some(&outer));
            plain.vadjustment().set_value(20.);
            assert_eq!(owner(&ports[1]), None);
            // A downward swipe over the inner scroller must not also scroll the outer one.
            outer.vadjustment().set_value(24.);
            let inner = ports[0].clone();
            let pad = controller(move |_| Some((touchpad(), ports_around(inner.upcast_ref()))));
            pad.emit_by_name::<()>("scroll-begin", &[]);
            for by in [-60_f64, -68.] {
                assert!(pad.emit_by_name::<bool>("scroll", &[&0_f64, &by]));
            }
            pad.emit_by_name::<()>("scroll-end", &[]);
            hand.shows("Heard inner").await;
            assert_eq!(outer.vadjustment().value(), 24.);
            hand.0.close();
        },
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_keydown_that_prevents_f5_keeps_it() {
    run_page(
        "a_keydown_that_prevents_f5_keeps_it",
        &nested(" keydown=key"),
        async {
            let hand = Hand::opened("Inner 0").await;
            hand.key("F5").await;
            rest().await;
            hand.shows("Heard key").await;
            hand.0.close();
        },
    );
}

#[cfg(feature = "commands")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_shortcut_of_the_app_keeps_f5() {
    run_page(
        "a_shortcut_of_the_app_keeps_f5",
        &nested("\n      button \"Own\" press=own aria-keyshortcuts=\"F5\""),
        async {
            let hand = Hand::opened("Inner 0").await;
            hand.key("F5").await;
            rest().await;
            hand.shows("Heard own").await;
            hand.0.close();
        },
    );
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn f5_skips_a_disabled_scroller() {
    let source = r#"component App
  state heard = ""
  state off = true
  action first
    heard = "first"
  action second
    heard = "second"
  view
    column width=390 height=400
      text `Heard ${heard}`
      scroll height=120 disabled=off refresh=first
        text "First"
      scroll height=120 refresh=second
        text "Second"
"#;
    run_page("f5_skips_a_disabled_scroller", source, async {
        let hand = Hand::opened("First").await;
        gtk4::prelude::GtkWindowExt::set_focus(&hand.0, None::<&Widget>);
        let disabled = port_of(&hand, "First");
        hand.key("F5").await;
        hand.shows("Heard second").await;
        assert!(ready(&disabled).is_none());
        hand.0.close();
    });
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn a_virtual_list_refreshes_by_pull_and_by_key() {
    let source = PAGE.replace(
        "scroll height=200",
        r#"list virtualized=true listStyle="none" estimated-item-height=30 height=200"#,
    );
    run_page(
        "a_virtual_list_refreshes_by_pull_and_by_key",
        &source,
        async {
            let page = Page::opened().await;
            lift(&page.finger(&[128.]));
            page.asked(1).await;
            page.hand.key("F5").await;
            page.asked(2).await;
            page.hand.0.close();
        },
    );
}
