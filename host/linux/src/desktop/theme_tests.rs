//! The page and the controls that GTK draws, under themes that are dark by any name.
use super::super::language::tests::at_a_desk;
use super::super::layers::{
    bounds,
    tests::{alone_in, labelled, Hand},
};
use super::super::scroll::keyed_tests::press;
use super::super::{api, start, windows, LaunchUrl};
use super::*;
use std::time::Duration;

const PAGE: &str = r#"component App
  state draft = "Typed"
  action light
    setScheme("light")
  action dark
    setScheme("dark")
  action system
    setScheme("system")
  action ask
    showModal("ask")
  view
    column width=500 height=440 gap=8 padding=8
      text "Words"
      input bind=draft aria-label="Draft" width=160 height=36
      row gap=8
        button "Press" width=100
        button "Plain" buttonStyle="plain" width=100
      select aria-label="Size" width=100 height=36
        option "Large" value="l"
      row gap=8
        button "Light" press=light
        button "Dark" press=dark
        button "System" press=system
        button "Ask" press=ask
        input type="checkbox" checked=true aria-label="Check" width=30 height=30
        input type="range" value=50 aria-label="Level" width=100 height=30
      row gap=8
        button "Panel" popovertarget="panel" width=124
        button "Night" popovertarget="night" width=124
        button "Menu" popovertarget="tools" width=124
      column id="panel" popover="manual" role="dialog" aria-label="Panel" width=120 height=40
        text "Inside"
      column id="night" popover="manual" role="dialog" aria-label="Night" color-scheme="dark" width=120 height=40
        text "Late"
      column id="tools" popover="auto" role="menu" width=120
        button "Rename" role="menuitem" width=120 height=36
      dialog id="ask" aria-label="Ask"
        text "Question"
"#;

/// "Late" is in a box that is always dark. GTK alone draws the list that says "Large".
const PARTS: [&str; 8] = [
    "Words", "Typed", "Press", "Plain", "Inside", "Late", "Rename", "Large",
];

/// A theme whose name does not say that it is dark, and that has no light look.
const MIDNIGHT: &str = "
@define-color theme_bg_color #1e1f29;
@define-color theme_fg_color #f8f8f2;
@define-color theme_base_color #282a36;
@define-color theme_text_color #f8f8f2;
@define-color theme_selected_bg_color #bd93f9;
window, .background { background-color: @theme_bg_color; color: @theme_fg_color; }
button, entry { background-color: @theme_base_color; color: @theme_text_color; }
";

fn luminance([b, g, r, _]: [u8; 4]) -> f32 {
    let linear = |v: u8| (f32::from(v) / 255.).powf(2.2);
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}

/// How light the commonest colour behind each part is, and the contrast of its letters with it.
fn look(hand: &Hand, parts: &[&'static str]) -> Vec<(&'static str, f32, f32)> {
    let window = &hand.0;
    let (w, h) = (window.width(), window.height());
    let snapshot = gtk4::Snapshot::new();
    gtk4::WidgetPaintable::new(Some(window)).snapshot(&snapshot, w.into(), h.into());
    let whole = gtk4::graphene::Rect::new(0., 0., w as f32, h as f32);
    let Some(node) = snapshot.to_node() else {
        return Vec::new();
    };
    let picture = window
        .renderer()
        .unwrap()
        .render_texture(node, Some(&whole));
    let mut bytes = vec![0; (w * h * 4) as usize];
    picture.download(&mut bytes, w as usize * 4);
    let pixels: Vec<[u8; 4]> = bytes.chunks(4).map(|p| p.try_into().unwrap()).collect();
    let part = |part: &&'static str| {
        let [x, y, width, height] = bounds(&labelled(window.upcast_ref(), part)?, window)?;
        let mut seen = std::collections::HashMap::<_, usize>::new();
        for row in y.max(0)..(y + height).min(h) {
            for column in x.max(0)..(x + width).min(w) {
                *seen.entry(pixels[(row * w + column) as usize]).or_default() += 1;
            }
        }
        let ground = luminance(*seen.iter().max_by_key(|(_, count)| **count)?.0);
        let contrast = |ink: f32| (ink.max(ground) + 0.05) / (ink.min(ground) + 0.05);
        let inks = seen.keys().map(|ink| contrast(luminance(*ink)));
        Some((*part, ground, inks.fold(1., f32::max)))
    };
    parts.iter().filter_map(part).collect()
}

/// Wait until each part can be read, on a page and beside a list of GTK that are dark or not.
async fn reads(hand: &Hand, when: &str, schemes: [bool; 2]) {
    shows(hand, when, &PARTS, schemes).await;
}

async fn shows(hand: &Hand, when: &str, parts: &[&'static str], [page, gtk]: [bool; 2]) {
    let mut seen = Vec::new();
    for _ in 0..250 {
        seen = look(hand, parts);
        let right = |&(part, ground, contrast): &(&str, f32, f32)| {
            let dark = match part {
                "Large" => gtk,
                "Late" => true,
                _ => page,
            };
            contrast > 4.5 && (ground < 0.2) == dark
        };
        if seen.len() == parts.len() && seen.iter().all(right) {
            return;
        }
        glib::timeout_future(Duration::from_millis(20)).await;
    }
    panic!("{when}: {seen:?}");
}

async fn opened() -> Hand {
    let hand = Hand::opened("Words").await;
    for (button, part) in [("Panel", "Inside"), ("Night", "Late"), ("Menu", "Rename")] {
        press(&hand, button);
        hand.shows(part).await;
    }
    hand
}

/// Open `page` on a desktop of its own.
fn at_a_themed_desk(
    name: &str,
    page: &'static str,
    environment: &[(&str, &str)],
    hand: impl std::future::Future<Output = ()> + 'static,
) {
    at_a_desk(name, || {
        alone_in(environment, name, hand, |name| {
            let plan = contract::compile(page).unwrap();
            let root = tempfile::tempdir().unwrap();
            let mut app = api::describe(root.path(), &plan, false)?;
            app.name = name;
            if exact_core_link::plan_uses_open_window(&plan) {
                return windows::run::<false, ()>(app, plan, LaunchUrl::default(), false, |_| {
                    Ok(())
                });
            }
            start::show::<false, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
        });
    });
}

async fn change_themes() {
    let data = std::path::PathBuf::from(std::env::var_os("XDG_DATA_HOME").unwrap());
    let midnight = data.join("themes/Midnight/gtk-4.0");
    std::fs::create_dir_all(&midnight).unwrap();
    std::fs::write(midnight.join("gtk.css"), MIDNIGHT).unwrap();

    let hand = opened().await;
    let theme = |name| hand.0.settings().set_gtk_theme_name(Some(name));
    let desk = desktop().unwrap();
    let prefer = |scheme| desk.set_string("color-scheme", scheme).unwrap();

    reads(&hand, "at first", [false, false]).await;
    // A theme with both looks takes the one that the app or else the desktop asks for.
    prefer("prefer-dark");
    reads(&hand, "a dark desktop", [true, true]).await;
    press(&hand, "Light");
    reads(&hand, "a light app on a dark desktop", [false, false]).await;
    prefer("prefer-light");
    press(&hand, "Dark");
    reads(&hand, "a dark app on a light desktop", [true, true]).await;
    press(&hand, "System");
    reads(&hand, "a light desktop", [false, false]).await;
    // A theme with one look decides, whatever the desktop prefers.
    theme("Midnight");
    reads(&hand, "a dark theme on a light desktop", [true, true]).await;
    press(&hand, "Light");
    reads(&hand, "a light app in a dark theme", [false, true]).await;
    press(&hand, "System");
    prefer("default");
    reads(&hand, "a dark theme", [true, true]).await;
    press(&hand, "Dark");
    theme("Default");
    reads(&hand, "a dark app in a light theme", [true, true]).await;
    press(&hand, "System");
    reads(&hand, "at last", [false, false]).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_the_page_and_its_controls_follow_one_theme() {
    let name = "appearance::theme_tests::seeded_the_page_and_its_controls_follow_one_theme";
    at_a_themed_desk(name, PAGE, &[], change_themes());
}

async fn keep_a_forced_theme() {
    let hand = opened().await;
    reads(&hand, "a forced theme", [true, true]).await;
    press(&hand, "Light");
    reads(&hand, "a light app", [false, true]).await;
    press(&hand, "Ask");
    shows(&hand, "its dialog", &["Question"], [false, true]).await;
    hand.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_theme_from_the_environment_decides_for_the_page() {
    let name = "appearance::theme_tests::seeded_a_theme_from_the_environment_decides_for_the_page";
    at_a_themed_desk(
        name,
        PAGE,
        &[("GTK_THEME", "Adwaita:dark")],
        keep_a_forced_theme(),
    );
}

#[cfg(feature = "custom-sidebar")]
const PANE: &str = r#"component App
  action light
    setScheme("light")
  view
    row width="100%" height="100%"
      aside toolbarPlacement="sidebar" aria-label="Side" width=200 padding=8
        text "Aside"
      column width=300 padding=8
        text "Words"
        button "Light" press=light
"#;

#[cfg(feature = "custom-sidebar")]
async fn keep_the_pane_readable() {
    let hand = Hand::opened("Aside").await;
    let pane = labelled(hand.0.upcast_ref(), "Aside").unwrap();
    assert!(pane.ancestor(gtk4::Paned::static_type()).is_some());
    let parts = ["Words", "Aside"];
    shows(&hand, "a forced theme", &parts, [true, true]).await;
    press(&hand, "Light");
    shows(&hand, "a light app", &parts, [false, true]).await;
    hand.0.close();
}

#[cfg(feature = "custom-sidebar")]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_sidebar_takes_the_scheme_of_the_app() {
    let name = "appearance::theme_tests::seeded_a_sidebar_takes_the_scheme_of_the_app";
    let forced = [("GTK_THEME", "Adwaita:dark")];
    at_a_themed_desk(name, PANE, &forced, keep_the_pane_readable());
}

const WINDOWS: &str = r#"routes nav:
  home "/"
  note "/note"
component App:
  state draft = "Typed"
  action dark:
    setScheme("dark")
  action open:
    openWindow(path("note"), reuse=false)
  view:
    column width=400 height=200 gap=8 padding=8:
      text `Page ${top(nav).url}`
      input bind=draft aria-label="Draft" width=160 height=36
      row gap=8:
        button "Press" width=100
        button "Plain" buttonStyle="plain" width=100
      select aria-label="Size" width=100 height=36:
        option "Large" value="l"
      row gap=8:
        button "Dark" press=dark
        button "Open" press=open
"#;

/// Each window has a scheme of its own, and GTK draws all of them in one look.
async fn choose_in_one_window() {
    let first = Hand::opened("Page /").await;
    press(&first, "Open");
    let note = || {
        let windows = Window::list_toplevels().into_iter();
        let mut windows = windows.filter_map(|w| w.downcast::<Window>().ok());
        windows.find(|w| labelled(w.upcast_ref(), "Page /note").is_some())
    };
    first.eventually(|_| note().is_some()).await;
    let other = Hand(note().unwrap());
    let parts = ["Page /note", "Typed", "Press", "Plain", "Large"];
    shows(&other, "at first", &parts, [false, false]).await;
    press(&first, "Dark");
    let own = ["Page /", "Typed", "Press", "Plain", "Large"];
    shows(&first, "a dark window", &own, [true, true]).await;
    shows(&other, "beside a dark window", &parts, [false, true]).await;
    first.0.close();
    shows(&other, "alone again", &parts, [false, false]).await;
    other.0.close();
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_a_window_stays_readable_beside_a_dark_one_and_after_it() {
    let name =
        "appearance::theme_tests::seeded_a_window_stays_readable_beside_a_dark_one_and_after_it";
    at_a_themed_desk(name, WINDOWS, &[], choose_in_one_window());
}

/// The windows of one app share the theme of GTK.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_a_window_hears_that_another_one_changed_the_theme() {
    let windows = [Window::new(), Window::new()];
    let theme = Rc::<Theme>::default();
    let watched = windows.each_ref().map(|window| {
        let (send, heard) = std::sync::mpsc::channel();
        let now = current(window, &theme);
        (Watch::start(window, &send, &theme, now), heard)
    });
    let [(asks, own), (_other, heard)] = &watched;
    let hears = || {
        while glib::MainContext::default().iteration(false) {}
        // The accent of the theme can change with its look.
        let differs = |heard| matches!(heard, Action::Appearance(s) if s.toolkit.is_some());
        assert!(!own.try_iter().any(differs), "it got what it asked for");
        match heard.try_iter().last() {
            Some(Action::Appearance(system)) => (system.dark, system.toolkit),
            _ => panic!("the other window heard nothing"),
        }
    };
    asks.pin(Some(true));
    assert_eq!(hears(), (false, Some(true)));
    asks.pin(None);
    assert_eq!(hears(), (false, None));
}

/// GTK's own preference can change while an app has a choice, and it decides again after that.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_a_preference_of_gtk_outlasts_the_choice_of_a_window() {
    let gtk = Settings::default().unwrap();
    for count in [1, 2] {
        let theme = Rc::<Theme>::default();
        let windows: Vec<_> = (0..count).map(|_| Window::new()).collect();
        let watched = windows.iter().map(|window| {
            let (send, _) = std::sync::mpsc::channel();
            Watch::start(window, &send, &theme, current(window, &theme))
        });
        let watched: Vec<_> = watched.collect();
        let settle = || while glib::MainContext::default().iteration(false) {};
        watched[0].pin(Some(false));
        gtk.set_gtk_application_prefer_dark_theme(true);
        settle();
        assert!(
            !draws_dark(&windows[0]),
            "the app's choice, {count} windows"
        );
        watched[0].pin(None);
        settle();
        assert!(draws_dark(&windows[0]), "GTK's preference, {count} windows");
        gtk.set_gtk_application_prefer_dark_theme(false);
        settle();
        assert!(!draws_dark(&windows[0]), "at last, {count} windows");
    }
}
