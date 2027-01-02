//! The order of Tab in a window, and where Tab goes on after the focused control has gone or
//! cannot keep the focus (HTML, "sequential focus navigation starting point", LLP 1231.000 D3).
use super::groups::{node, Groups, Node};
use super::*;
use exact_core_engine::recovery::recovery_order;
use gtk4::prelude::GtkWindowExt;
use gtk4::DirectionType;

/// The part of the order that an element and what it holds take. The window can put the widget of
/// a fixed box elsewhere, so parents of widgets do not tell what an element holds.
#[derive(Clone, Copy, Default)]
pub(super) struct Span {
    from: u32,
    to: u32,
}

impl Span {
    fn covers(self, other: Self) -> bool {
        (self.from..self.to).contains(&other.from)
    }

    fn holds(self, other: Self) -> bool {
        self.from != other.from && self.covers(other)
    }
}

/// The elements in the order of the tree. Frames have them in the order of painting. A scroller
/// stands both before and after what it holds. An open panel follows its opener, as in HTML
/// ("focus navigation scope owner"): each of `panels` is an opener and what it opened.
pub(super) fn reading(scene: &exact_scene::Snapshot, panels: &[(u32, u32)]) -> Vec<(u32, Span)> {
    let mut order: Vec<(u32, Span)> = Vec::new();
    let mut next: Vec<_> = scene.roots().iter().rev().map(|&id| (id, None)).collect();
    while let Some((id, start)) = next.pop() {
        let Some(item) = scene.item(id) else {
            continue;
        };
        let at = order.len();
        let Some(start): Option<usize> = start else {
            let from = at as u32;
            order.push((id, Span { from, to: from }));
            next.push((id, Some(at)));
            let children = item.children.iter().rev();
            let inline = children.filter(|&&child| !panels.iter().any(|&(_, root)| root == child));
            next.extend(inline.map(|&child| (child, None)));
            continue;
        };
        order[start].1.to = at as u32;
        if item.node.flags & exact_scene::flag::SCROLLS != 0 {
            order.push(order[start]);
        }
        let opened = panels.iter().rev().filter(|&&(opener, _)| opener == id);
        next.extend(opened.map(|&(_, root)| (root, None)));
    }
    order
}

/// Where the place is in relation to its element.
#[derive(Clone, Copy, PartialEq)]
enum Side {
    /// The element itself had the focus.
    Own,
    /// The control that had the focus came later beside the element.
    After,
    /// It was the first control in the element.
    Inside,
}

/// A place in the order of the page.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Place {
    /// Without an element, the place is at the top of the page.
    at: Option<Node>,
    side: Side,
}

impl Place {
    pub(super) fn own(at: Node) -> Self {
        Self {
            at: Some(at),
            side: Side::Own,
        }
    }

    /// Whether the control that had the focus has left the page.
    pub(super) fn vacant(&self) -> bool {
        self.side != Side::Own
    }

    /// The same place once only the elements that `stays` names are left of `order`.
    pub(super) fn follow(self, order: &[(Node, Span)], stays: impl Fn(Node) -> bool) -> Self {
        let Some(at) = self.at.filter(|&at| !stays(at)) else {
            return self;
        };
        let end = order.iter().position(|o| o.0 == at).unwrap_or(0);
        let left = order[..end].iter().rfind(|o| stays(o.0));
        Self {
            at: left.map(|o| o.0),
            side: match left {
                Some(o) if !o.1.holds(order[end].1) => Side::After,
                _ => Side::Inside,
            },
        }
    }

    /// Where the controls before the place end in `order`, and where those after it start.
    pub(super) fn cut(self, order: &[(Node, Span)]) -> [usize; 2] {
        let first = self.at.and_then(|at| order.iter().position(|o| o.0 == at));
        let Some(first) = first else {
            return [0; 2];
        };
        match self.side {
            Side::Own => [first, first + 1],
            Side::Inside => [first + 1; 2],
            Side::After => {
                let last = order.iter().rposition(|o| order[first].1.covers(o.1));
                [last.unwrap_or(first) + 1; 2]
            }
        }
    }
}

/// A control in the order of the page. GTK knows whether it takes the focus.
#[derive(Clone)]
pub(super) struct Spot {
    pub at: Node,
    pub span: Span,
    pub widget: Widget,
    /// Tab does not pass over it.
    pub stops: bool,
    /// The controls inside have places of their own in the order.
    pub holds: bool,
}

impl Spot {
    /// Whether Tab could stop at the control.
    fn takes(&self) -> bool {
        fn within(widget: &Widget) -> bool {
            let mut inner = std::iter::successors(widget.first_child(), |w| w.next_sibling());
            widget.is_focusable() || inner.any(|w| w.is_mapped() && within(&w))
        }
        let on = self.stops && self.widget.is_mapped() && self.widget.is_sensitive();
        let takes = || match self.holds {
            true => native::front(&self.widget).is_focusable(),
            false => within(&self.widget),
        };
        on && !native::concealed(&self.widget) && takes()
    }
}

fn nodes(order: &[Spot]) -> Vec<(Node, Span)> {
    order.iter().map(|spot| (spot.at, spot.span)).collect()
}

fn around(widget: &Widget) -> impl Iterator<Item = Widget> {
    std::iter::successors(Some(widget.clone()), |w| w.parent())
}

/// Whether its `visibility` hides the control, or leaves of a box only what it holds.
pub(super) fn hidden(widget: &Widget) -> bool {
    let label = || widget.is::<Label>() && !widget.is_child_visible();
    native::concealed(widget) || native::hollowed(widget) || label()
}

/// Leave the window without a focus. When the focused widget stops showing, GTK gives the focus to
/// another control after it paints, unless a widget that shows takes the focus before.
fn release(window: &Window) {
    if let Some(shows) = window.child() {
        gtk4::prelude::RootExt::set_focus(window, Some(&shows));
    }
    GtkWindowExt::set_focus(window, None::<&Widget>);
}

#[derive(Default)]
pub(super) struct Places {
    order: RefCell<Rc<Vec<Spot>>>,
    /// What had the focus when the dialog opened, and the toolbar or grid around it.
    opener: Cell<Option<(Place, Option<Node>)>>,
    /// While nothing has the focus: where Tab starts.
    start: Cell<Option<Place>>,
}

impl Places {
    /// Another page starts at its top.
    pub(super) fn turn(&self) {
        self.opener.take();
        self.start.take();
    }

    /// The focus has moved, so Tab starts from it.
    pub(super) fn restart(&self) {
        self.start.take();
    }

    pub(super) fn arrange(&self, order: Vec<Spot>) {
        self.order.replace(Rc::new(order));
    }

    /// The control of the page that has the focus.
    fn read(&self, window: &Window) -> Option<Place> {
        let focus = GtkWindowExt::focus(window)?;
        let order = self.order.borrow();
        let own = |w: Widget| order.iter().find(|spot| spot.widget == w);
        Some(Place::own(around(&focus).find_map(own)?.at))
    }
}

impl Groups {
    /// A dialog opens and takes the focus. A list that paints its rows
    /// itself names the `row` that had it.
    pub(super) fn cover(&self, window: &Window, row: Option<Target>) {
        let start = self.places.start.take();
        let row = row.map(|t| Place::own(node(t)));
        let place = row.or_else(|| self.places.read(window)).or(start);
        if let Some(place) = place {
            let group = place.at.and_then(|at| self.group_left_at(at));
            self.places.opener.set(Some((place, group)));
        }
    }

    /// Before the widgets change, follow each place to the next frame. Returns that of the focus,
    /// which `focused` has if it is known.
    pub(super) fn hold_places(
        &self,
        window: &Window,
        focused: Option<Target>,
        controls: &[Control],
    ) -> Option<Place> {
        let places = &self.places;
        let order = places.order.borrow().clone();
        let known = |at: &Node| order.iter().any(|spot| spot.at == *at);
        let stays = |at| controls.iter().any(|c| node(c.target) == at);
        let follow = |place: Place| match place.at {
            Some(at) if !stays(at) => place.follow(&nodes(&order), stays),
            _ => place,
        };
        let opener = places.opener.take();
        places
            .opener
            .set(opener.map(|(place, group)| (follow(place), group)));
        places.start.set(places.start.take().map(follow));
        let place = focused.map(node).filter(known).map(Place::own);
        place.or_else(|| places.read(window)).map(follow)
    }

    /// The neighbour that takes the place of a dialog's opener in its toolbar or grid.
    pub(super) fn neighbour(&self) -> Option<Widget> {
        let (_, group) = self.places.opener.get()?;
        let last = self.last_of(group?)?;
        match hidden(&last) {
            true => self.beside(&last),
            false => Some(last),
        }
    }

    /// After a frame is mounted: if its page took the focus from the control at `focus`, or a
    /// dialog could not return it, Tab starts at that place.
    pub(super) fn settle_places(
        &self,
        window: &Window,
        focus: Option<Place>,
        closed: bool,
        recover: bool,
    ) {
        let places = &self.places;
        let opener = closed.then(|| places.opener.take()).flatten();
        self.let_go(window, recover);
        let start = places.start.take();
        let focused = GtkWindowExt::focus(window);
        // GTK leaves the focus on a control of the dialog that has closed, and takes it from one
        // that is turned off only when it draws.
        let lost = |w: &Widget| closed && !w.is_mapped() || !w.is_sensitive();
        if focused.as_ref().is_some_and(lost) {
            GtkWindowExt::set_focus(window, None::<&Widget>);
        } else if focused.is_some() {
            return;
        }
        let left = opener.map(|(place, _)| place).or(focus);
        // An action that calls `blur()` leaves no place.
        let kept = |place: &Place| {
            let order = places.order.borrow();
            let own = order.iter().find(|spot| Some(spot.at) == place.at);
            let own = own.map(|spot| &spot.widget);
            place.vacant() || own.is_none_or(|w| hidden(w) || native::stop(w).is_none())
        };
        let left = left.filter(kept);
        if left.is_some() {
            release(window);
        }
        places.start.set(left.or(start.filter(kept)));
    }

    /// Take the focus from a control that its `visibility` hides. The neighbour in its toolbar or
    /// grid gets it, or else Tab goes on from its place.
    pub(super) fn let_go(&self, window: &Window, recover: bool) {
        let Some(focus) = GtkWindowExt::focus(window).filter(hidden) else {
            return;
        };
        if recover && self.beside(&focus).is_some_and(|w| w.grab_focus()) {
            return;
        }
        let place = self.places.read(window);
        release(window);
        self.places.start.set(place);
    }

    /// The neighbour of a member that hides.
    fn beside(&self, member: &Widget) -> Option<Widget> {
        let shown = self.shown.borrow();
        shown.iter().find_map(|group| {
            let at = group.stops.iter().position(|w| w == member)?;
            let mut order = recovery_order(&group.group.cells, at).into_iter();
            let next = order.find(|&i| group.stops[i].is_sensitive() && !hidden(&group.stops[i]));
            next.map(|i| group.stops[i].clone())
        })
    }

    /// Moves the focus in the order of the page, and around it through what the window has beside
    /// `page`, such as the title bar. False leaves the move to GTK, which orders by position.
    pub(super) fn tab(&self, window: &Window, page: &Widget, direction: DirectionType) -> bool {
        let back = direction == DirectionType::TabBackward;
        let order = self.places.order.borrow().clone();
        let start = self.places.start.take();
        let focus = GtkWindowExt::focus(window);
        // A menu of GTK has a surface and a Tab order of its own.
        let own = |w: &Widget| {
            w.native()
                .is_none_or(|n| n == *window.upcast_ref::<gtk4::Native>())
        };
        if !focus.as_ref().is_none_or(own) {
            return false;
        }
        // The focus of a field is in the text inside it.
        let listed = focus.iter().flat_map(around).find_map(|w| {
            let at = order.iter().rposition(|spot| spot.widget == w)?;
            Some((at, focus.as_ref() == Some(native::front(&w))))
        });
        let (mut before, mut after) = (order.len(), 0);
        if let Some((at, own)) = listed {
            // GTK moves the focus from what the page does not order.
            if order[at].holds && !own {
                return false;
            }
            // A text can have several links, so ask the current control too.
            let inner = usize::from(!order[at].holds);
            (before, after) = (at + inner, at + 1 - inner);
        } else if let Some(place) = start.filter(|_| focus.is_none()) {
            [before, after] = place.cut(&nodes(&order));
        }
        let passed = self.passed(window);
        let elsewhere = self.elsewhere();
        let enter = |spot: &Spot| {
            let mut groups = elsewhere.iter().filter(|_| spot.widget.is_mapped());
            let Some(&group) = groups.find(|&&group| node(group) == spot.at) else {
                return false;
            };
            self.enter(group, back);
            // If the group has no item, Tab goes on from the same place.
            self.places.start.set(start);
            true
        };
        let areas = [window.titlebar(), window.child(), Some(page.clone())];
        const PAGE: usize = 2;
        let inside = |area: &Widget| focus.as_ref().is_some_and(|w| w.is_ancestor(area));
        let from = match focus {
            Some(_) if !inside(page) && focus.as_ref() != Some(page) => {
                usize::from(!areas[0].as_ref().is_some_and(inside))
            }
            _ => PAGE,
        };
        (0..=areas.len()).any(|step| {
            let at = (from + if back { 2 * areas.len() - step } else { step }) % areas.len();
            if at == PAGE {
                let spots = match (step, back) {
                    (0, true) => &order[..before],
                    (0, false) => &order[after..],
                    _ => &order[..],
                };
                let on = focus.as_ref().map(|w| (w, step == 0));
                return match back {
                    true => walk(spots.iter().rev(), &order, direction, &passed, on, enter),
                    false => walk(spots.iter(), &order, direction, &passed, on, enter),
                };
            }
            let Some(area) = areas[at].as_ref().filter(|area| *area != page) else {
                return false;
            };
            if step != 0 {
                // GTK searches on from the child that each container names as its last focus.
                let mut inner = Some(area.clone());
                while let Some(w) = inner {
                    inner = w.focus_child();
                    w.set_focus_child(None::<&Widget>);
                }
            }
            page.set_can_focus(false);
            let taken = area.child_focus(direction);
            page.set_can_focus(true);
            taken
        })
    }
}

/// Give the focus to the first of `spots` that takes it, which are some of those of the `page`.
/// `on` has the focus, and whether the walk leaves it or comes back to it around the window. `enter`
/// ends the walk at a group where the engine finds the item.
fn walk<'a>(
    spots: impl Iterator<Item = &'a Spot>,
    page: &[Spot],
    direction: DirectionType,
    passed: &[Widget],
    on: Option<(&Widget, bool)>,
    enter: impl Fn(&Spot) -> bool,
) -> bool {
    let mut entered = Vec::new();
    for spot in spots {
        if enter(spot) {
            return true;
        }
        if !spot.stops {
            continue;
        }
        let Spot { widget, holds, .. } = spot;
        if !widget.is_mapped()
            || passed.contains(native::front(widget))
            || native::concealed(widget)
        {
            continue;
        }
        let here =
            on.filter(|(w, _)| *w == native::front(widget) || !holds && w.is_ancestor(widget));
        // The walk can start inside a scroller, and then meets it only once.
        let empty = || {
            !on.is_some_and(|(w, _)| w.is_ancestor(widget))
                && !page.iter().any(|s| spot.span.holds(s.span) && s.takes())
        };
        let taken = if !holds {
            widget.child_focus(direction) || matches!(here, Some((_, false)))
        } else if let Some((_, leaves)) = here {
            !leaves
        } else if widget.is::<gtk4::ScrolledWindow>() && !entered.contains(&widget) && !empty() {
            // As in GTK, a scroller takes the focus only if nothing in it does.
            entered.push(widget);
            false
        } else {
            native::front(&widget).is_focusable() && widget.grab_focus()
        };
        if taken {
            // GTK scrolls over several frames, and a row out of view cannot be lifted.
            if here.is_none() {
                scroll::reveal(widget, false);
            }
            return true;
        }
    }
    false
}

#[cfg(all(test, feature = "commands"))]
#[path = "places_tests.rs"]
mod tests;
