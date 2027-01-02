//! Read the members and the cell positions of toolbars and grids from a Linux presentation.
use super::*;
use crate::focus_group::{boundary, item_role, radio_button, Place};
use exact_core_engine::recovery::recovery_order;
use exact_scene::Role;
use std::collections::HashSet;

/// A `focus` of the action has priority when its element can take the focus.
pub(super) fn allowed(
    active: bool,
    aim: &[(u32, crate::host::Aimed)],
    controls: &[Control],
) -> bool {
    let takes = |node: u32| {
        controls.iter().any(|c| match c.target.node == node {
            true => c.enabled,
            false => inline::word(c, node).is_some_and(|(_, word)| word.takes_focus()),
        })
    };
    active
        && !aim
            .iter()
            .any(|(node, action)| matches!(action, crate::host::Aimed::Focus) && takes(*node))
}

/// The toolbars and grids whose own actions hear the keys. The keys of a text field are its own.
pub(super) fn keyed(
    scene: &exact_scene::Snapshot,
    companion: &exact_core_engine::TerminalCompanion,
) -> HashSet<u32> {
    let role = |id: u32| {
        if companion.modal_box(id) {
            return Role::Dialog;
        }
        scene.role(id).unwrap_or(Role::None)
    };
    let listens = |id: &u32| {
        let kind = scene.item(*id).and_then(|item| Kind::of(item.node.kind));
        kind != Some(Kind::Field)
    };
    let heard = companion
        .nodes
        .iter()
        .filter(|(_, meta)| meta.supplies_keys);
    heard
        .map(|(&id, _)| id)
        .filter(listens)
        .filter_map(|id| {
            std::iter::successors(Some(id), |&id| scene.parent(id)).find(|&id| boundary(role(id)))
        })
        .collect()
}

/// `presses` says that a box has a press of its own.
fn member(kind: Kind, presses: bool) -> bool {
    presses
        || matches!(
            kind,
            Kind::Button | Kind::Pressable | Kind::Checkbox | Kind::Switch
        )
}

pub(super) fn selected(c: &Control) -> bool {
    use exact_scene::state;
    let mask = if c.written == Role::Radio {
        state::CHECKED
    } else {
        state::SELECTED
    };
    c.state & mask != 0
}

/// Whether the keys of a group pass over the control.
pub(super) fn passed(c: &Control) -> bool {
    !c.enabled || c.hidden || c.state & exact_scene::state::ARIADISABLED != 0
}

fn eligible(c: &Control) -> bool {
    !passed(c) && member(c.kind, c.presses_itself())
}

/// The items of listboxes and trees that their keys pass over.
pub(super) fn passed_items(controls: &[Control]) -> HashSet<(u32, u32)> {
    let items = controls.iter().filter_map(|c| c.items.as_deref());
    items.flat_map(|items| items.off()).collect()
}

/// The controls that can take the place of one that goes.
fn live(controls: &[Control]) -> HashSet<Target> {
    let off = passed_items(controls);
    let live = controls.iter().filter(|c| eligible(c)).map(|c| c.target);
    live.filter(|&t| !off.contains(&groups::node(t))).collect()
}

/// The controls of a toolbar or a grid on this page.
pub(super) type Group = crate::focus_group::Group<Target>;

impl Group {
    fn candidates(
        self,
        focused: Target,
        live: HashSet<Target>,
    ) -> Option<impl Iterator<Item = Target>> {
        let at = self.stops.iter().position(|&t| t == focused)?;
        Some(
            recovery_order(&self.cells, at)
                .into_iter()
                .map(move |i| self.stops[i])
                .filter(move |t| live.contains(t)),
        )
    }
}

/// The mounted elements by widget.
pub(super) type Mounted<'a> = HashMap<Widget, (Target, &'a Native)>;

pub(super) fn mounted(widgets: &HashMap<Target, Native>) -> Mounted<'_> {
    let natives = widgets.iter();
    natives.map(|(&t, n)| (n.widget.clone(), (t, n))).collect()
}

/// Reads a group from the widgets. The siblings of the last mounted tree keep their order until
/// the first widget is rebound.
pub(super) fn read(
    owner: &Native,
    nodes: &Mounted<'_>,
    selected: impl Fn(Target) -> bool,
    sides: impl Fn(Target, &Widget) -> (f64, f64),
) -> Group {
    let mut group = Group::new(owner.written);
    let mut stack = vec![(owner.widget.clone(), Place::default(), false)];
    while let Some((widget, mut place, mut hidden)) = stack.pop() {
        if widget != owner.widget {
            if let Some(&(target, native)) = nodes.get(&widget) {
                if boundary(native.written) || !widget.is_sensitive() {
                    continue;
                }
                hidden |= native.hidden() || native.off;
                place = place.child(
                    target.node,
                    native.written,
                    (!group.radio() || native.written == Role::Radio) && selected(target),
                    || sides(target, &widget),
                );
                let presses = native::pressed(&native.widget);
                let takes = member(native.kind, presses);
                if group.accepts(native.written, native.kind, presses, takes) {
                    group.add(place, target.node, target, hidden);
                }
            }
        }
        let children = std::iter::successors(widget.last_child(), WidgetExt::prev_sibling);
        stack.extend(children.map(|child| (child, place, hidden)));
    }
    group
}

pub(super) fn replacements(
    old: &HashMap<Target, Native>,
    focused: Target,
    controls: &[Control],
) -> Option<impl Iterator<Item = Target>> {
    let current = old.get(&focused)?;
    if !member(current.kind, native::pressed(&current.widget)) {
        return None;
    }
    let owner = std::iter::successors(current.parent, |p| old.get(p)?.parent)
        .find_map(|p| old.get(&p).filter(|n| boundary(n.written)))?;
    if !matches!(owner.written, Role::Grid | Role::Toolbar | Role::Radiogroup)
        && item_role(owner.written) != Some(current.written)
    {
        return None;
    }
    let live = live(controls);
    if live.contains(&focused) {
        return None;
    }
    let sides = |_, cell: &Widget| {
        cell.compute_bounds(&owner.widget)
            .map_or((f64::NAN, f64::NAN), |b| {
                (b.x() as f64, (b.x() + b.width()) as f64)
            })
    };
    read(owner, &mounted(old), |_| false, sides).candidates(focused, live)
}

/// The keyboard group around a control of the direct presenter.
#[cfg(feature = "wayland-desktop")]
pub(super) fn owner(controls: &[Control], member_of: Target) -> Option<&Control> {
    let find = |t: Target| controls.iter().find(|c| c.target == t);
    let current = find(member_of).filter(|c| member(c.kind, c.presses_itself()))?;
    std::iter::successors(current.parent, |p| find(*p)?.parent)
        .find_map(|p| find(p).filter(|c| boundary(c.written)))
        .filter(|c| match c.written {
            Role::Radiogroup => {
                radio_button(current.written, current.kind, current.presses_itself())
            }
            Role::Grid | Role::Toolbar => true,
            role => item_role(role) == Some(current.written),
        })
}

#[cfg(feature = "wayland-desktop")]
pub(super) fn read_direct(controls: &[Control], owner: &Control) -> Group {
    let mut places = HashMap::from([(owner.target, (Place::default(), 0))]);
    let mut group = Group::new(owner.written);
    for c in controls {
        let Some((parent, origin)) = c.parent.as_ref().and_then(|p| places.get(p)) else {
            continue;
        };
        if boundary(c.written) || !c.enabled {
            continue;
        }
        let x = origin + c.rect.x;
        let selected = (!group.radio() || c.written == Role::Radio) && selected(c);
        let place = parent.child(c.target.node, c.written, selected, || {
            (x as f64, x as f64 + c.rect.w as f64)
        });
        let takes = member(c.kind, c.presses_itself());
        if group.accepts(c.written, c.kind, c.presses_itself(), takes) {
            group.add(place, c.target.node, c.target, passed(c));
        }
        places.insert(c.target, (place, c.content_left(x)));
    }
    if let Some(items) = &owner.items {
        group.choose(items, |&t| groups::node(t));
    }
    group
}

#[cfg(feature = "wayland-desktop")]
pub(super) fn direct(old: &[Control], focused: Target, controls: &[Control]) -> Option<Target> {
    let group = read_direct(old, owner(old, focused)?);
    let next = group.candidates(focused, live(controls))?.next();
    next
}

#[cfg(all(test, any(feature = "context-menus", feature = "wayland-desktop")))]
pub(super) const EXAMPLE: &str = r#"component App:
  state tools = ["bold", "italic", "code"]
  state rows = [1, 2, 3, 4, 5, 6]
  state locked = false
  state hidden = false
  state moved = false
  state gone = false
  action drop(name: string):
    tools = tools.filter(tool => tool != name)
  action lock:
    locked = true
  action hide:
    hidden = true
  action cut(row: number):
    rows = rows.filter(other => other != row)
  action vanish:
    gone = true
    focus("off")
  action leave:
    moved = true
    focus("done")
  view:
    column:
      row role="toolbar" aria-label="Format":
        for tool in tools key=tool:
          button tool testId=tool aria-label=`Remove ${tool}` press=drop(tool)
        button "Lock" testId="Lock" aria-label="Lock tools" disabled=locked press=lock
        row role="toolbar" aria-label="More":
          button "New"
        button "Help" testId="Help" aria-label="Show help"
      row role="toolbar" aria-label="Visibility":
        button "Hide" testId="Hide" aria-hidden=hidden press=hide
        button "Skip" aria-hidden=true
        button "Done" id="done" testId="Done"
      row role="toolbar" aria-label="Refused":
        button "First" testId="First"
        button "Off" id="off" disabled=true
        if !gone:
          button "Gone" testId="Gone" press=vanish
      scroll testId="files" height=90 width=300:
        column role="grid" aria-label="Files":
          for row in rows key=row:
            row role="row" height=44:
              button `File ${row}` role="gridcell" testId=`File ${row}` width=80 press=cut(row)
              row role="gridcell" width=210:
                if row == 1:
                  button "Skip" width=44 aria-hidden=true
                button "Open" width=(row == 2 ? 108 : 40)
                button `Cut ${row}` testId=`Cut ${row}` aria-label=`Remove row ${row}` press=cut(row)
      scroll testId="tools" height=60 width=300:
        column role="toolbar" aria-label="Tools":
          if !moved:
            button "Leave" testId="Leave" press=leave
          view height=300
          button "Far" testId="Far"
"#;

#[cfg(all(test, any(feature = "context-menus", feature = "wayland-desktop")))]
pub(super) const MOVES: [(&str, &str); 9] = [
    ("Cut 1", "Cut 2"),
    ("Cut 2", "Cut 3"),
    ("File 6", "File 5"),
    ("Cut 5", "Cut 4"),
    ("Lock", "Help"),
    ("italic", "code"),
    ("Hide", "Done"),
    ("Gone", "First"),
    ("Leave", "Done"),
];

#[cfg(all(test, feature = "context-menus"))]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn group_recovery_on_gtk() {
    use gtk4::ScrolledWindow;
    use layers::tests::{in_window, labelled, Hand};
    let name = "recovery::group_recovery_on_gtk";
    in_window(name, contract::compile(EXAMPLE).unwrap(), async {
        let hand = Hand::opened("bold").await;
        let button = |name| {
            labelled(hand.0.upcast_ref(), name)
                .unwrap()
                .parent()
                .unwrap()
        };
        let scroll = |name| {
            button(name)
                .ancestor(ScrolledWindow::static_type())
                .and_downcast::<ScrolledWindow>()
                .unwrap()
                .vadjustment()
        };
        // GTK scrolls to what gets the focus, in later frames.
        let passed = Rc::new(Cell::new(false));
        let far = passed.clone();
        button("Far").connect_has_focus_notify(move |_| far.set(true));
        for (from, to) in MOVES {
            if from == "File 6" {
                let axis = scroll(from);
                axis.set_value(axis.upper());
                assert!(axis.value() > 0.);
            }
            assert!(button(from).grab_focus());
            hand.focused(from).await;
            hand.key("space").await;
            hand.focused(to).await;
        }
        assert!(!passed.get(), "the focus went by way of Far");
        assert_eq!(scroll("Far").value(), 0.);
        hand.0.close();
    });
}

#[cfg(all(test, feature = "context-menus"))]
#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn focus_outside_a_group_on_gtk() {
    use layers::tests::{in_window, labelled, Hand};
    let source = r#"routes nav:
  home "/":
    note "/note"
    other "/other"

component App:
  state swapped = false
  state left = false
  state unread = false
  action hide:
    unread = true
    nav = push(nav, "/note")
  action leave:
    left = true
    nav = push(nav, "/other")
  action swap:
    swapped = true
    focus("off")
  view:
    column:
      button "Hide" aria-hidden=unread press=hide
      if !swapped:
        button "Swap" press=swap
      button "Off" id="off" disabled=true
      if !left:
        button "Leave" press=leave
      button "Below"
"#;
    let name = "recovery::focus_outside_a_group_on_gtk";
    in_window(name, contract::compile(source).unwrap(), async {
        let hand = Hand::opened("Hide").await;
        let press = |name: &'static str| {
            let button = labelled(hand.0.upcast_ref(), name).unwrap().parent();
            assert!(button.unwrap().grab_focus());
            let hand = &hand;
            async move {
                hand.focused(name).await;
                hand.key("space").await;
            }
        };
        press("Hide").await;
        hand.shows("Back").await;
        hand.focused("Hide").await;
        // Another page gives the focus to Back. On the same page Tab goes on from the place.
        press("Leave").await;
        hand.focused("Back").await;
        press("Swap").await;
        while labelled(hand.0.upcast_ref(), "Swap").is_some() {
            glib::timeout_future(std::time::Duration::from_millis(20)).await;
        }
        hand.key("Tab").await;
        hand.focused("Below").await;
        hand.0.close();
    });
}
