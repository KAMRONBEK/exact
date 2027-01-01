//! Which components draw their `children` in a `list` or a `scroll`, and which calls of one lower
//! by the scroller around their `children` (`LLP 1243.002` D4).

use crate::components_admit_sites::{attrs_of, holding, holding_slot_wrappers};
use crate::components_frames::is_scroller;
use crate::tags::AttrTarget;
use contract_syntax::{is_scroll_document, Attr, Component, Expr, File, Node};
use exact_kernel_style::StyleId;
use std::collections::{BTreeMap, BTreeSet};

/// The components with `children` in a scroller or a sized box, of their own or of a component that
/// they call.
pub(crate) struct Scrolled<'a> {
    scrollers: BTreeSet<&'a str>,
    /// Those whose scroller can be a list with the platform's rows.
    lists: BTreeSet<&'a str>,
    /// Those whose `children` are the rows of a virtualized list.
    row_windows: BTreeSet<&'a str>,
    /// Those of `row_windows` whose list has a border.
    bordered: BTreeSet<&'a str>,
    /// Those whose caller or placement decides how to size a scroll in `children`.
    sized: BTreeSet<&'a str>,
    /// In a native build, those with `children` in boxes that place an element with a `position`
    /// differently, and those that have such an element.
    repeated: BTreeSet<&'a str>,
    positioned: BTreeSet<&'a str>,
    windows: std::cell::OnceCell<BTreeSet<&'a str>>,
    /// In a native build, those that hold a part of a popover, also in the `children` of a call.
    popovers: BTreeSet<&'a str>,
    file: &'a File,
}

impl<'a> Scrolled<'a> {
    pub(crate) fn new(file: &'a File, native: bool) -> Self {
        let components = if native { &file.components[..] } else { &[] };
        let slots = |c: &Component| {
            Node::walk(&c.view)
                .filter(|n| matches!(n, Node::Children { .. }))
                .count()
        };
        let style = |name: &str| style_of(file, name);
        let mut repeated = holding_slot_wrappers(components, |c| slots(c) > 1);
        repeated.retain(|name| {
            let c = components.iter().find(|c| c.name == *name);
            let places = c.map(|c| places(c, components, &style)).unwrap_or_default();
            let mut heights = places.iter().map(|place| place.height);
            let first = heights.next().flatten();
            first.is_none() || !heights.all(|height| height == first)
        });
        let positioned = if repeated.is_empty() {
            BTreeSet::new()
        } else {
            holding(components, |c| {
                Node::walk(&c.view).any(|n| has_position(n, file))
            })
        };
        let components = &file.components;
        let around = |holds: fn(&Component, &str, &[Attr]) -> bool| {
            holding_slot_wrappers(components, |c| {
                Node::walk(&c.view).any(|n| {
                    matches!(n, Node::Element { tag, attrs, children, .. }
                        if holds(c, tag, attrs) && draws(children))
                })
            })
        };
        // A shared fill has one set of styles. Expand a scroll at its placements
        // when only some of them give it the height of a vertical panel.
        let mut sized = around(|c, _, attrs| crate::scroll_bounds::sized_by_call(c, attrs));
        sized.extend(holding_slot_wrappers(components, |c| {
            if slots(c) < 2 {
                return false;
            }
            let places = places(c, components, &style);
            places.iter().any(|p| p.vertical) && places.iter().any(|p| !p.vertical)
        }));
        Self {
            scrollers: around(|_, tag, _| is_scroller(tag)),
            lists: around(|_, tag, attrs| {
                tag == "list" && !attrs.iter().any(|a| a.name == "listStyle")
            }),
            row_windows: around(|_, tag, attrs| crate::collection::is_virtual_list(tag, attrs)),
            bordered: around(|_, tag, attrs| {
                crate::collection::is_virtual_list(tag, attrs)
                    && attrs.iter().any(|a| property(a).starts_with("border"))
            }),
            sized,
            repeated,
            positioned,
            windows: std::cell::OnceCell::new(),
            popovers: if native {
                popovers(file)
            } else {
                BTreeSet::new()
            },
            file,
        }
    }

    pub(crate) fn has_popover(&self, name: &str) -> bool {
        self.popovers.contains(name)
    }

    pub(crate) fn in_sized_box(&self, name: &str) -> bool {
        self.sized.contains(name)
    }

    /// Whether the `children` of `name` can be the platform's rows. A component there stays
    /// inline, as it does in such a list without the call.
    pub(crate) fn in_list(&self, name: &str) -> bool {
        self.lists.contains(name)
    }

    /// Whether the `children` of `name` are the rows of a virtualized list. A component at the root
    /// of a row stays inline there, as it does in such a list without the call.
    pub(crate) fn in_window(&self, name: &str) -> bool {
        self.row_windows.contains(name)
    }

    pub(crate) fn forwards_window(&self, name: &str, rejected: impl Fn(&str) -> bool) -> bool {
        let Some(c) = self.file.components.iter().find(|c| c.name == name) else {
            return false;
        };
        Node::walk(&c.view).any(|n| {
            matches!(n, Node::Use { name, children, .. }
                if self.in_window(name) && draws(children) && rejected(name))
        })
    }

    /// Keep nested windows visible to the depth check in collection lowering.
    pub(crate) fn has_window(&self, name: &str) -> bool {
        self.windows
            .get_or_init(|| holding(&self.file.components, |c| Node::walk(&c.view).any(windowed)))
            .contains(name)
    }

    /// A section among the direct children takes the platform's rows off a default list.
    pub(crate) fn sectioned(&self, name: &str, children: &[Node]) -> bool {
        self.in_list(name) && crate::cells::sectioned(children)
    }

    /// Specialize a bare list for sections. A swipe can be lowered once only if every place
    /// draws the row the same way. Leave windows and differently positioned fills inline.
    pub(crate) fn reads_children(&self, name: &str, children: &[Node]) -> bool {
        let positioned = |n: &Node| match n {
            Node::Use { name, .. } => self.positioned.contains(name.as_str()),
            _ => has_position(n, self.file),
        };
        if !self.scrollers.contains(name) {
            return false;
        }
        let swipe = children.iter().any(crate::swipe_rows::says);
        if self.in_window(name)
            && (swipe || !one_loop(children, self.bordered.contains(name), self.file))
            || Node::walk(children).any(windowed)
            || self.repeated.contains(name) && Node::walk(children).any(positioned)
            || self.has_popover(name) && (self.sectioned(name, children) || swipe)
        {
            return true;
        }
        let sectioned = self.sectioned(name, children);
        if !sectioned && !swipe {
            return false;
        }
        let components = &self.file.components;
        let Some(c) = components.iter().find(|c| c.name == name) else {
            return true;
        };
        if sectioned {
            return swipe
                || !matches!(&c.view[..], [Node::Element { tag, children, .. }]
                if tag == "list" && matches!(&children[..], [Node::Children { .. }]));
        }
        let places = places(c, components, &|name| style_of(self.file, name));
        places.is_empty() || !(places.iter().all(|p| p.rows) || places.iter().all(|p| p.cards))
    }
}

/// Whether `children` are one loop of one element, or of a call that expands to one, that every
/// host can window. The calls share one list, so a row that a page has to build whole would make
/// it build the rows of the other calls too. `bordered` says whether the list has a border.
fn one_loop(children: &[Node], bordered: bool, file: &File) -> bool {
    let [Node::Each { body, .. }] = children else {
        return false;
    };
    let mut row = body.as_slice();
    // A component that calls itself has no root element.
    for _ in 0..=file.components.len() {
        match row {
            [Node::Use { name, .. }] => {
                let Some(called) = file.components.iter().find(|c| c.name == *name) else {
                    return false;
                };
                row = &called.view;
            }
            [root @ Node::Element { tag, .. }] => return flows(root, tag, bordered, file),
            _ => return false,
        }
    }
    false
}

/// Whether the root of a row is a box, a text, an image or a press target in normal flow, whose
/// height the list can read or measure. The web measures a computed height only without a margin
/// or a minimum on the row and without a border on the list.
fn flows(row: &Node, tag: &str, bordered: bool, file: &File) -> bool {
    let boxed = matches!(tag, "column" | "row" | "view" | "box" | "text");
    let styles = styles_of(row, file);
    let measured = boxed
        && !bordered
        && !styles
            .iter()
            .any(|a| property(a) == "min-height" || property(a).starts_with("margin"));
    (boxed || matches!(tag, "image" | "button" | "link"))
        && !has_position(row, file)
        && styles.iter().all(|a| {
            let pixels = match &a.value {
                Expr::Number(n, _) => *n >= 0.,
                Expr::Str(length, _) => length.ends_with("px") && !length.starts_with('-'),
                _ => false,
            };
            match property(a) {
                "min-height" => pixels,
                "height" => pixels || measured && !matches!(&a.value, Expr::Str(h, _) if h.contains('%')),
                "display" => {
                    matches!(&a.value, Expr::Str(d, _) if matches!(d.as_str(), "block" | "flex" | "grid"))
                }
                "top" | "right" | "bottom" | "left" | "transform" | "max-height" => false,
                name if name.starts_with("margin") => pixels,
                name => !name.starts_with("inset"),
            }
        })
}

/// Whether the virtualized list of `c` with these `attrs` and `children` lowers alike for every
/// loop that a call supplies. The list says how high a row is, since each call has rows of its own,
/// and it reads no key of a row.
pub(crate) fn check_window(
    c: &Component,
    attrs: &[Attr],
    children: &[Node],
) -> Result<(), &'static str> {
    let slots = Node::walk(&c.view).filter(|n| matches!(n, Node::Children { .. }));
    if slots.count() > 1 {
        if !contract_syntax::inline::switches_window_rows(c) {
            return Err("virtual-list-children-in-multiple-places");
        }
        if Node::walk(&c.view).any(|node| {
            matches!(node, Node::Element { attrs: other, children, .. }
                if matches!(contract_syntax::inline::window_body(children), [Node::Children { .. }])
                    && !same_window(attrs, other))
        }) {
            return Err("virtual-lists-differ");
        }
    }
    let shared = matches!(
        contract_syntax::inline::window_body(children),
        [Node::Children { .. }]
    ) && attrs.iter().any(|a| a.name == "estimated-item-height")
        && !attrs.iter().any(|a| {
            matches!(
                a.name.as_str(),
                "keep-mounted" | "display" | "class" | "press" | "scroll-snap-type"
            )
        });
    shared.then_some(()).ok_or("placed-scroller")
}

/// Whether two lists decide alike, for any loop, how high a row is, whether the web measures it
/// and whether a contextual host mounts every row. One loop has one answer to each.
fn same_window(left: &[Attr], right: &[Attr]) -> bool {
    let decides = |attrs: &[Attr]| -> Vec<Attr> {
        let reads = |a: &&Attr| {
            let name = property(a);
            ["border", "padding", "estimated-item-"]
                .iter()
                .any(|prefix| name.starts_with(prefix))
                || matches!(
                    name,
                    "gap" | "row-gap" | "column-gap" | "scroll-start" | "scroll-restoration"
                )
        };
        attrs.iter().filter(reads).cloned().collect()
    };
    let [left, right] = [left, right].map(decides);
    let sets = |a: &Attr| match crate::tags::attr(property(a)) {
        Some(AttrTarget::Styles(rows)) => rows,
        Some(AttrTarget::Shorthand) => crate::shorthands::rows(property(a)),
        _ => &[],
    };
    let place = |a: &Attr| {
        right
            .iter()
            .position(|b| a.name == b.name && contract_syntax::same::same(&a.value, &b.value))
    };
    let places: Option<Vec<_>> = left.iter().map(place).collect();
    // Of two attributes that set one property, the later one wins.
    left.len() == right.len()
        && places.is_some_and(|places| {
            left.iter().enumerate().all(|(i, a)| {
                left[..i].iter().zip(&places).all(|(before, at)| {
                    *at < places[i] || !sets(a).iter().any(|row| sets(before).contains(row))
                })
            })
        })
}

/// The property that `a` sets, without its condition.
fn property(a: &Attr) -> &str {
    a.name.rsplit(' ').next().unwrap_or_default()
}

/// Keep native menus, named anchors and range sources with their placement.
fn popovers(file: &File) -> BTreeSet<&str> {
    let places = |name: &str, args: &[Expr]| {
        matches!(name, "showPopover" | "togglePopover") && args.len() > 2
    };
    let mut actions = file.components.iter().flat_map(|c| &c.actions);
    let sourced = actions.any(|a| contract_syntax::inline::any_command(&a.body, &places));
    let menu = file.components.iter().any(|c| {
        Node::walk(&c.view).any(|node| {
            attrs_of(node)
                .any(|a| a.name == "role" && matches!(&a.value, Expr::Str(r, _) if r == "menu"))
        })
    });
    let part = |a: &Attr| match a.name.as_str() {
        "anchor-name" | "contextPopover" | "interestfor" => true,
        "commandfor" | "popovertarget" | "popover" => menu,
        "id" => sourced,
        _ => false,
    };
    let mut found = holding(&file.components, |c| {
        Node::walk(&c.view).any(|n| attrs_of(n).any(part))
    });
    loop {
        let before = found.len();
        for c in &file.components {
            for n in Node::walk(&c.view) {
                let Node::Use { name, children, .. } = n else {
                    continue;
                };
                if Node::walk(children).any(|n| match n {
                    Node::Use { name, .. } => found.contains(name.as_str()),
                    Node::Children { .. } => found.contains(c.name.as_str()),
                    n => attrs_of(n).any(part),
                }) {
                    found.insert(name);
                }
            }
        }
        if found.len() == before {
            return found;
        }
    }
}

/// Whether a call's children hold the page's own scroll. The boxes around that scroller decide
/// whether the window can scroll it, so the call stays inline and the plan has them all.
pub(crate) fn holds_page(children: &[Node]) -> bool {
    Node::walk(children).any(|n| {
        let Node::Element {
            tag,
            positional,
            attrs,
            ..
        } = n
        else {
            return false;
        };
        positional.iter().any(|word| is_scroll_document(tag, word))
            || attrs
                .iter()
                .any(|a| a.name == "document" && !matches!(a.value, Expr::Bool(false, _)))
    })
}

fn windowed(n: &Node) -> bool {
    matches!(n, Node::Element { tag, attrs, .. }
        if crate::collection::is_virtual_list(tag, attrs))
}

fn style_of<'a>(file: &'a File, name: &str) -> Option<&'a [Attr]> {
    let style = file.styles.iter().find(|s| s.name == name)?;
    Some(&style.attrs[..])
}

/// The attributes of `n` and the rows of its class.
fn styles_of(n: &Node, file: &File) -> Vec<Attr> {
    let style = |name: &str| style_of(file, name);
    let mut attrs: Vec<_> = attrs_of(n).cloned().collect();
    let class = crate::class::rows(&attrs, &style, &[]).ok().flatten();
    attrs.extend(class.into_iter().flat_map(|(_, rows)| rows));
    attrs
}

/// Whether `n` has a `position` other than a literal `static`, also from its class. The others are
/// attributes that lower to one.
fn has_position(n: &Node, file: &File) -> bool {
    styles_of(n, file).iter().any(|a| {
        let name = a.name.rsplit(' ').next();
        matches!(name, Some("multiple" | "toolbarPlacement"))
            || name == Some("position") && !matches!(&a.value, Expr::Str(v, _) if v == "static")
    })
}

/// Whether one lowering of the `children` of `c` fits every scroller that holds them: they are the
/// platform's rows at each place or at none.
pub(crate) fn one_scroller(
    c: &Component,
    components: &[Component],
    styles: &BTreeMap<&str, &[Attr]>,
) -> bool {
    alike(&places(c, components, &|name| styles.get(name).copied()))
}

fn alike(places: &BTreeSet<Place>) -> bool {
    places.iter().all(|place| place.rows) || !places.iter().any(|place| place.rows)
}

/// Whether a native host can read the `children` of `c` at one place. It gives a declaration one
/// inset, from the first place (`Plan::layout_parents`), and checks the rows of a list by the
/// first element there that holds them.
pub(crate) fn one_place(
    c: &Component,
    components: &[Component],
    styles: &BTreeMap<&str, &[Attr]>,
) -> bool {
    let places = places(c, components, &|name| styles.get(name).copied());
    let mut held = BTreeMap::new();
    let mut once = |place: &Place| {
        (place.list).is_none_or(|list| *held.entry(list).or_insert(place.element) == place.element)
    };
    alike(&places) && places.iter().all(&mut once)
}

fn draws(nodes: &[Node]) -> bool {
    Node::walk(nodes).any(|n| matches!(n, Node::Children { .. }))
}

/// What is directly around one `children` of a component.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Place<'n> {
    /// The element, or `None` where that is the one around the call.
    tag: Option<&'n str>,
    vertical: bool,
    /// Whether it is a list with the platform's rows.
    pub(crate) rows: bool,
    pub(crate) cards: bool,
    /// The element itself, and the outermost list around the place.
    element: Option<*const Node>,
    list: Option<*const Node>,
    /// Whether the element is a virtualized list.
    pub(crate) window: bool,
    /// Whether the element has a fixed height, if it is a scroller without a `position`. Such a
    /// scroller contains the absolute children of a shared call.
    height: Option<bool>,
}

/// Each place where `c` draws its `children`, also through a component that it calls.
pub(crate) fn places<'n, 's>(
    c: &'n Component,
    components: &'n [Component],
    style: &dyn Fn(&str) -> Option<&'s [Attr]>,
) -> BTreeSet<Place<'n>> {
    let mut found = BTreeSet::new();
    let outside = Place {
        tag: None,
        vertical: false,
        rows: false,
        cards: false,
        element: None,
        list: None,
        window: false,
        height: None,
    };
    let calls = &mut vec![c.name.as_str()];
    visit(&c.view, outside, components, style, calls, &mut found);
    found
}

/// The parent that the `children` of a call under `call` lower by. Where the places differ, no
/// element that needs a certain parent fits them all, so it is one that none needs.
pub(crate) fn parent<'n>(places: &BTreeSet<Place<'n>>, call: Option<&'n str>) -> Option<&'n str> {
    let mut tags = places.iter().map(|place| place.tag.or(call));
    let first = tags.next().unwrap_or(call);
    if tags.all(|tag| tag == first) {
        first
    } else {
        Some("view")
    }
}

fn visit<'n, 's>(
    nodes: &'n [Node],
    place: Place<'n>,
    components: &'n [Component],
    style: &dyn Fn(&str) -> Option<&'s [Attr]>,
    calls: &mut Vec<&'n str>,
    found: &mut BTreeSet<Place<'n>>,
) {
    for node in nodes {
        match node {
            Node::Children { .. } => {
                found.insert(place);
            }
            Node::Element {
                tag,
                attrs,
                children,
                ..
            } if draws(children) => {
                let class = crate::class::rows(attrs, style, &[]).ok().flatten();
                let mut all = class.map_or_else(Vec::new, |(_, rows)| rows);
                all.extend(attrs.iter().cloned());
                let place = Place {
                    tag: Some(tag),
                    vertical: crate::scroll_bounds::vertical(&all),
                    rows: crate::cells::rows(tag, &all, children, false),
                    cards: crate::cells::cards(tag, &all),
                    element: Some(node),
                    list: place.list.or((tag == "list").then_some(node)),
                    window: windowed(node),
                    height: (is_scroller(tag) && !all.iter().any(|a| a.name == "position"))
                        .then(|| {
                            all.iter()
                                .rfind(|a| crate::tags::rows(a).contains(&StyleId::Height))
                        })
                        .and_then(|a| match a.map(|a| &a.value) {
                            None => Some(false),
                            Some(Expr::Number(..)) => Some(true),
                            Some(_) => None,
                        }),
                };
                visit(children, place, components, style, calls, found);
            }
            Node::Element { .. } => {}
            Node::Use { name, children, .. } if draws(children) => {
                let callee = components.iter().find(|c| c.name == *name);
                let Some(callee) = callee.filter(|_| !calls.contains(&name.as_str())) else {
                    continue;
                };
                let mut inner = BTreeSet::new();
                calls.push(name);
                visit(&callee.view, place, components, style, calls, &mut inner);
                calls.pop();
                for place in inner {
                    visit(children, place, components, style, calls, found);
                }
            }
            Node::Use { .. } => {}
            region => {
                for list in region.child_lists() {
                    visit(list, place, components, style, calls, found);
                }
            }
        }
    }
}
