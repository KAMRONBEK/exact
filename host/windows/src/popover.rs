//! The menu that a button of the page opens, and where it stands (LLP 1271.005 D13).
//!
//! The window's half, which shows it, is `win32/popover.rs`.
use super::*;
use display::{
    frame::Grid,
    host::menus::Opened,
    paint::{part_of_source, Control},
    Rect,
};

/// The part of a menu that stands at a coordinate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Edge {
    /// The left or the upper one.
    Near,
    Middle,
    /// The right or the lower one.
    Far,
}

/// A menu to show. The numbers count pixels of the window's client area.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub menu: Opened,
    pub icons: Icons,
    /// Each opener, its visible bounds and whether a press keeps the menu open.
    pub buttons: Vec<(u32, Rect, bool)>,
    /// The box to leave uncovered, if the menu does not lie over it.
    pub beside: Option<Rect>,
    pub across: (i32, Edge),
    pub down: (i32, Edge),
    /// The menu is to the left or the right of its box.
    pub sideways: bool,
}

impl Shown {
    pub fn opener(&self, x: i32, y: i32) -> Option<(u32, bool)> {
        let mut buttons = self.buttons.iter().rev();
        buttons.find(|b| b.1.contains(x, y)).map(|b| (b.0, b.2))
    }
}

pub type Icons = std::collections::BTreeMap<u32, display::Picture>;

pub(crate) fn icons<C: Sources>(
    host: &Host<C>,
    side: u32,
    rows: &[Option<display::host::status::Row>],
) -> Icons {
    rows.iter()
        .flatten()
        .filter_map(|row| {
            let display::host::status::Face::Drawn(image) = host.row_symbol(row, side)? else {
                return None;
            };
            Some((row.node, (*image).clone()))
        })
        .collect()
}

fn menu_icons<C: Sources>(host: &Host<C>, side: u32, menu: &Opened, out: &mut Icons) {
    out.extend(icons(host, side, &menu.rows));
    for child in &menu.children {
        menu_icons(host, side, child, out);
    }
}

impl Shown {
    /// Publishing a move can race with Escape. Resume only if the host ended tracking.
    pub fn resumes(&self, shown: &Self, ended_by_host: bool) -> bool {
        ended_by_host && self.menu.serial == shown.menu.serial
    }
}

impl<C: Sources> Display<C> {
    /// The menu to show where a context menu was asked for, or at its button, or at the box that
    /// it names while that shows, or in the middle of the window when an action named no source.
    /// None when it has only lines, or when neither shows, as with a button that is scrolled away.
    pub fn popover(&self) -> Option<Shown> {
        let host = &self.host;
        let menu = host.opened_menu()?;
        menu.rows.iter().flatten().next()?;
        let frame = host.presented()?;
        let grid = Grid::new(host.size(), self.view.shown);
        let shows = |c: &Control| !c.rect.intersect(c.clip).is_empty();
        let find = |controls: &[Control], node| {
            let mut found = controls.iter().filter(|c| c.node == node);
            found.next_back().copied()
        };
        let buttons = frame
            .controls
            .iter()
            .filter(|c| shows(c))
            .filter_map(|b| {
                let keeps = host.keeps_menu(b.node)?;
                Some((b.node, grid.rect(b.rect.intersect(b.clip)), keeps))
            })
            .collect();
        let mut icons = Icons::new();
        let side = (16. * grid.scale().0).round().clamp(16., 256.) as u32;
        menu_icons(host, side, &menu, &mut icons);
        // A pointer has no extent, and the menu of a key leaves the focused element uncovered.
        if let Some([x, y, w, h]) = menu.binding.anchor {
            let at = Rect { x, y, w, h };
            let beside = (!at.is_empty()).then(|| grid.rect(at));
            let shown = place(menu, icons, grid.rect(at), buttons);
            return Some(Shown { beside, ..shown });
        }
        if host.centres_menu() {
            let (w, h) = self.view.shown;
            let (across, down) = ((w as i32 / 2, Edge::Middle), (h as i32 / 2, Edge::Middle));
            return Some(Shown {
                menu,
                icons,
                buttons,
                beside: None,
                across,
                down,
                sideways: false,
            });
        }
        let named = host.menu_anchor().and_then(|n| find(&frame.places, n));
        // The source of an action need not be a control.
        let source = |n| menu.binding.command.and_then(|_| find(&frame.places, n));
        let opener = menu.binding.opener.node;
        let opener = find(&frame.controls, opener).or_else(|| source(opener));
        // Without a source, only the box that the menu names itself can show.
        if opener.is_none() && menu.binding.command.is_none() {
            return None;
        }
        let opener = opener.filter(shows);
        let at = match menu.binding.command.filter(|c| c.part.is_some()) {
            Some(command) => {
                let source = opener?;
                part_of_source(&command, source.rect, source.rect.intersect(source.clip))?
            }
            None => named.filter(shows).or(opener)?.rect,
        };
        Some(place(menu, icons, grid.rect(at), buttons))
    }

    /// The menu to show in the window. One that cannot show closes, so that it does not open later.
    pub fn settle_popover(&mut self, minimized: bool) -> Result<Option<Shown>, String> {
        let shown = self.popover().filter(|_| !minimized);
        if shown.is_none() {
            if let Some(menu) = self.host.opened_menu() {
                self.host.close_menu(menu.serial, None)?;
                // No other input has to follow, and a reader heard that the button expanded.
                if let Some(frame) = self.host.presented() {
                    self.view.publish_tree(&self.host, &frame.places);
                }
            }
        }
        Ok(shown)
    }
}

fn place(menu: Opened, icons: Icons, at: Rect, buttons: Vec<(u32, Rect, bool)>) -> Shown {
    // From 1, the top, the bottom, the left and the right.
    let [side, cross] = menu.binding.sides();
    let sideways = matches!(side, 3 | 4);
    // Beside the box.
    let next = |start, length, before| match before {
        true => (start, Edge::Far),
        false => (start + length, Edge::Near),
    };
    // Along the box: level with one of its edges, in a corner next to it, or in the middle.
    let level = |start, length, [low, high]: [u32; 2]| match cross {
        c if c == low => (start + length, Edge::Far),
        c if c == high => (start, Edge::Near),
        c if c == low + 4 => next(start, length, true),
        c if c == high + 4 => next(start, length, false),
        _ => (start + length / 2, Edge::Middle),
    };
    let over = menu.binding.area == exact_schema::PositionArea::Center;
    let (across, down) = match side {
        3 | 4 => (next(at.x, at.w, side == 3), level(at.y, at.h, [1, 2])),
        1 | 2 => (level(at.x, at.w, [3, 4]), next(at.y, at.h, side == 1)),
        _ if over => (level(at.x, at.w, [3, 4]), level(at.y, at.h, [1, 2])),
        // Without a side it stands below, level with the edge where a line starts.
        _ if menu.binding.rtl => ((at.x + at.w, Edge::Far), next(at.y, at.h, false)),
        _ => ((at.x, Edge::Near), next(at.y, at.h, false)),
    };
    Shown {
        menu,
        icons,
        buttons,
        beside: (!over).then_some(at),
        across,
        down,
        sideways,
    }
}

#[cfg(any(windows, test))]
#[derive(Debug, PartialEq)]
pub(crate) enum Click {
    Pass,
    Consume,
    Show(u32),
}

#[cfg(any(windows, test))]
pub(crate) fn filter_click(message: u32, held: &mut Option<u32>, hit: Option<u32>) -> Click {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    match message {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            *held = hit;
            if hit.is_some() {
                Click::Consume
            } else {
                Click::Pass
            }
        }
        WM_LBUTTONUP => match held.take() {
            Some(button) if hit == Some(button) => Click::Show(button),
            Some(_) => Click::Consume,
            None => Click::Pass,
        },
        _ => Click::Pass,
    }
}

#[test]
fn a_filtered_show_press_acts_only_on_release_over_the_same_button() {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    for down in [WM_LBUTTONDOWN, WM_LBUTTONDBLCLK] {
        let mut held = None;
        for release in [None, Some(2), Some(1)] {
            assert_eq!(filter_click(down, &mut held, Some(1)), Click::Consume);
            let expected = if release == Some(1) {
                Click::Show(1)
            } else {
                Click::Consume
            };
            assert_eq!(filter_click(WM_LBUTTONUP, &mut held, release), expected);
            assert_eq!(filter_click(WM_LBUTTONUP, &mut held, release), Click::Pass);
        }
        assert_eq!(filter_click(down, &mut held, None), Click::Pass);
    }
}
