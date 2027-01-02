//! Turn one staged scene into the controls and the ground a presenter shows.
use super::*;
use crate::focus_group::Choices;

fn material(palette: paint::Palette, meta: &exact_core_engine::TerminalNodeMeta) -> Option<u32> {
    let base = match meta.background_material.as_deref()? {
        "glass" if palette.dark => 0x202024aa,
        "glass" => 0xe9e9eeaa,
        "glass-clear" => 0xffffff60,
        _ => return None,
    };
    Some(meta.glass_tint.map_or(base, |pair| palette.pick(pair)))
}

impl Inner {
    fn read(
        host: &Surface<'_>,
        node: exact_scene::Node,
        background: Option<exact_scene::Paint>,
    ) -> Option<Box<Self>> {
        let clip = host
            .view
            .snapshot
            .row::<exact_scene::ClipRect>(node.node)
            .map(|(c, _)| {
                [
                    c.y,
                    node.width - c.x - c.width,
                    node.height - c.y - c.height,
                    c.x,
                ]
                .map(|edge| edge.round() as i32)
            });
        let field = |p: exact_scene::Paint| {
            let edges = [p.top, p.right, p.bottom, p.left];
            let padding = host.engine.terminal_padding(node.node)?;
            Some(std::array::from_fn(|i| edges[i] + padding[i]))
        };
        let insets = host.view.companion.insets.get(&node.node).copied();
        let text = match Kind::of(node.kind) {
            Some(Kind::Field) => background.and_then(field).or(insets),
            _ => insets,
        };
        (clip.is_some() || text.is_some()).then(|| {
            Box::new(Self {
                clip,
                text: text.unwrap_or_default(),
                ..Default::default()
            })
        })
    }
}

#[cfg_attr(test, derive(Default))]
pub(super) struct Pictures<'a> {
    pub previous: u64,
    /// Where the session clock reads zero.
    pub zero: motion::Clock,
    pub palette: paint::Palette,
    /// The presenter composes every box itself, so none is painted into the ground.
    pub whole: bool,
    #[cfg(feature = "commands")]
    pub panes: &'a [String],
    #[cfg(feature = "reader")]
    pub documents: Option<&'a reader::Documents>,
    #[cfg(feature = "showcase")]
    pub registry: Option<&'a dyn regions::Registry>,
    pub lines: Option<&'a HashMap<u32, lines::Row>>,
    /// Whether an element of the app has an `intersect` action.
    pub observed: bool,
    /// Whether an element of the app can show inside a hidden one.
    pub nests: bool,
    /// Whether an element of the app has `aria-actions`.
    pub acts: bool,
    /// Whether the app opens other windows.
    pub apart: bool,
    pub drawings: HashMap<u32, vector::Graphic>,
    pub photos: HashMap<u32, raster::Photo>,
    #[cfg(feature = "videos")]
    pub videos: Option<&'a api::videos::Sources>,
    pub images: &'a [exact_core_engine::ImageNodeRow],
}

impl Control {
    /// Where the content of a box at `left` starts. Leftward content starts at its right end.
    pub fn content_left(&self, left: i32) -> i32 {
        match &self.port {
            Some(port) if port.leftward => left - (port.extent.0 - self.rect.w).max(0),
            _ => left,
        }
    }

    /// A box or a text that takes a press itself, such as an `option` of the app.
    pub fn presses_itself(&self) -> bool {
        matches!(self.kind, Kind::Box | Kind::Text) && self.meta.has_press
    }
}

/// What takes a press on a text: nothing around it, a box with a `press`, or a button.
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Within {
    Page,
    Box,
    Button,
}

/// Whether a canvas has a widget of its own.
const CANVASES: bool = cfg!(any(feature = "canvas-trial", feature = "surfaces"));

pub(super) fn reserve_list(controls: &mut Vec<Control>, mounted: usize) {
    let slots = (1 + 2 * mounted.min(63)).next_power_of_two();
    controls.reserve(slots.saturating_sub(controls.len()));
}

/// An element that the author did not number takes the number that the engine gave the row
/// of the virtualized list around it.
fn number_from_row(
    host: &Surface<'_>,
    scene: &exact_scene::Snapshot,
    node: u32,
    role: Role,
    facts: &mut Option<Box<exact_core_engine::WidgetFacts>>,
) {
    let written = facts.as_ref().map_or(0, |f| f.position.max(f.row));
    let mut above = scene.parent(node).filter(|_| written == 0);
    while let Some(id) = above {
        match scene.role(id) {
            Some(Role::Listitem) => {
                let Some(row) = host.engine.widget_facts(id) else {
                    return;
                };
                let facts = facts.get_or_insert_default();
                if role == Role::Row {
                    facts.row = row.position;
                } else {
                    facts.position = row.position;
                    facts.size = facts.size.or(row.size);
                }
                return;
            }
            Some(Role::Listbox | Role::Tree | Role::Grid | Role::Treegrid | Role::Table) => return,
            _ => above = scene.parent(id),
        }
    }
}

/// The elements in a dialog in reading order, those with `autofocus` before the others. One with
/// `tabindex=-1` counts only with `autofocus`, as in a browser.
pub(super) fn stops(host: &Surface<'_>, dialog: Target) -> Vec<Target> {
    let (scene, companion) = (host.view.snapshot, host.view.companion);
    let mut inside = Vec::new();
    let mut next = vec![dialog.node];
    while let Some(item) = next.pop().and_then(|node| scene.item(node)) {
        inside.push(Target {
            visit: dialog.visit,
            node: item.node.node,
            generation: item.node.generation,
        });
        next.extend(item.children.iter().rev());
    }
    let asks = |t: &Target| {
        let asks = companion.node(t.node).and_then(|m| m.preferences.as_ref());
        asks.is_some_and(|p| p.autofocus)
    };
    let passed = |t: &Target| {
        let meta = companion.node(t.node);
        meta.is_some_and(|m| m.negative_tab_index())
    };
    inside.retain(|t| asks(t) || !passed(t));
    inside.sort_by_key(|t| !asks(t));
    inside
}

pub(super) fn project<const MOTION: bool>(
    fills: &mut Vec<paint::Quad>,
    host: &Surface<'_>,
    ground: Option<crate::Frame>,
    visits: &Visits,
    routed: bool,
    parts: &HashMap<u32, exact_core_engine::ReorderPart>,
    Pictures {
        previous,
        zero,
        palette,
        whole,
        #[cfg(feature = "commands")]
        panes,
        #[cfg(feature = "reader")]
        documents,
        #[cfg(feature = "showcase")]
        registry,
        lines,
        observed,
        nests,
        acts,
        apart,
        mut drawings,
        mut photos,
        #[cfg(feature = "videos")]
        videos,
        images,
    }: Pictures<'_>,
    #[cfg(feature = "world-trial")] receipt: &mut Receipt,
) -> Result<(crate::Painted, Vec<Control>, Option<Modal>), String> {
    let active = visits.active;
    let scene = host.view.snapshot;
    let companion = host.view.companion;
    let skip = MOTION && crate::skip_transitions(companion, previous);
    #[cfg(all(feature = "commands", feature = "origin"))]
    let addresses = std::cell::OnceCell::new();
    for meta in companion.nodes.values() {
        if let Some(data) = &meta.dataset {
            api::check_dataset_for::<MOTION>(data, meta.has_gesture)?;
        }
    }
    let symbol_ink = images
        .iter()
        .filter(|row| row.kind == 2)
        .filter_map(|row| Some((row.node, row.tint?)))
        .collect::<HashMap<_, _>>();
    let top = paint::open_dialogs(companion).last();
    let described = std::cell::OnceCell::new();
    let describe = |node: u32, ids: &str| {
        let named = described.get_or_init(|| {
            let references = || {
                let all = companion.nodes.values();
                all.filter_map(|m| m.described_by.as_deref())
                    .flat_map(str::split_ascii_whitespace)
            };
            let wanted: std::collections::HashSet<_> = references().collect();
            companion.nearest(scene, |id| wanted.contains(id))
        });
        let texts = ids
            .split_ascii_whitespace()
            .filter_map(|id| named.find(scene, node, id))
            .map(|id| paint::label(scene, id));
        texts.collect::<Vec<_>>().join(" ")
    };
    let mut dialog = None;
    let mut in_dialog = false;
    #[cfg(feature = "custom-sidebar")]
    let sidebar_root = host
        .view
        .sidebar_host
        .filter(|s| s.separated)
        .and_then(|_| companion.custom_sidebar());
    #[cfg(not(feature = "custom-sidebar"))]
    let sidebar_root = None;
    let in_sidebar = std::cell::Cell::new(false);
    let mut controls = Vec::new();
    let mut delegated = std::collections::HashSet::new();
    let mut groups = HashMap::new();
    // The buttons that hold something.
    let mut buttons = HashMap::<u32, crate::Rect>::new();
    let mut unsupported = None;
    let mut unread = None;
    let mut movers = std::collections::HashSet::new();
    let hovers = !scene.rows::<exact_scene::HoverFeedback>().is_empty()
        || companion.nodes.values().any(|m| m.held.is_some());
    let owners = native::hover::owners(scene, companion);
    let keyed = std::cell::OnceCell::new();
    let offering = std::cell::OnceCell::new();
    // Whether `aria-actions` names a mounted button on this node.
    let offers = |node: u32| {
        let read = || {
            let written = scene.rows::<Authored>().keys().map(|&node| node as u32);
            let all = companion.access_actions(host.engine, written);
            all.into_iter().map(|(owner, _)| owner).collect()
        };
        let all = || -> &std::collections::HashSet<u32> { offering.get_or_init(read) };
        acts && all().contains(&node)
    };
    #[cfg(feature = "world-trial")]
    {
        receipt.canvas = None;
    }
    let over_world = ground.is_some();
    let mut canvas = ground.as_ref().map(crate::Frame::bounds);
    // A compiled list draws its rows' captions itself.
    let mut compiled = false;
    let blends = std::cell::Cell::new(false);
    let window = palette;
    let mut native = |node: u32, kind: Kind, mut rect: crate::Rect, palette: paint::Palette| {
        blends.set(false);
        if kind == Kind::Canvas && canvas == Some(rect) {
            #[cfg(feature = "world-trial")]
            if top.is_none() && !host.inert(node) {
                let generation = scene.item(node).unwrap().node.generation;
                receipt.canvas = Some((
                    Target {
                        visit: active,
                        node,
                        generation,
                    },
                    host.view.size,
                ));
            }
            canvas = None;
            return true;
        }
        if delegated.contains(&node) || matches!(kind, Kind::SvgPart | Kind::Head) {
            return true;
        }
        let item = scene.item(node).unwrap();
        let flags = item.node.flags;
        let fixed = |id| host.nav.fixed.iter().find(|f| f.node == id);
        // The sparse display omits ordinary boxes. Their children remain visible.
        let mut meta = companion
            .node(node)
            .cloned()
            .unwrap_or_else(exact_core_engine::TerminalNodeMeta::plain);
        let button = matches!(kind, Kind::Button | Kind::Pressable);
        if button || matches!(kind, Kind::Box | Kind::Text) && meta.has_press {
            meta.retain_focus = companion.retains_focus(scene, node);
        }
        if button {
            meta.opacity = item.node.drawn_opacity(meta.opacity, meta.disabled_styled);
        }
        if let Some(fixed) = fixed(node) {
            // Only a window-pinned widget sits outside the holder itself.
            for id in fixed.path.iter().rev().skip(usize::from(!fixed.pinned)) {
                let around = scene.item(*id).zip(companion.node(*id));
                meta.opacity *= around.map_or(1., |(i, m)| {
                    i.node.drawn_opacity(m.opacity, m.disabled_styled)
                });
            }
        }
        let role = if meta.href.is_some() {
            Role::Link
        } else {
            scene.role(node).unwrap_or(Role::None)
        };
        let mut name = scene.name(node).unwrap_or_default();
        if let Role::Option | Role::Treeitem | Role::Row = role {
            number_from_row(host, scene, node, role, &mut meta.widget);
        }
        let authored = scene
            .row::<Authored>(node)
            .map(|(r, _)| *r)
            .unwrap_or_default();
        // An authored ancestor can own a main-window widget. The pane starts a new
        // coordinate space, so no widget in it can attach above the aside.
        let pane = sidebar_root.filter(|_| in_sidebar.get());
        let pane_root = Some(node) == pane;
        if companion.modal_box(node) {
            in_dialog = true;
            if top == Some(node) {
                let motion = meta.motion.take().filter(|_| MOTION);
                let motion = motion.map(|m| {
                    let plan = host.engine.plan();
                    motion::Motion::read(*m, plan, scene, companion, node, skip, zero)
                });
                dialog = Some(Modal {
                    target: Target {
                        visit: active,
                        node,
                        generation: item.node.generation,
                    },
                    palette,
                    opacity: meta.opacity,
                    motion: motion.transpose().unwrap_or_else(|why| {
                        unread.get_or_insert(why);
                        None
                    }),
                    veil: paint::veil(&host.view, node, palette, |_| {}),
                    material: material(palette, &meta),
                    radius: scene
                        .row::<exact_scene::Paint>(node)
                        .map_or(0., |(p, _)| p.top_left_x),
                    rect,
                    title: name,
                    alert: role == Role::Alertdialog,
                    stops: None,
                    meta: Box::new(meta),
                });
            }
            // The card covers the frame, and shows it while it fades. Its widgets draw all of it.
            blends.set(true);
            return true;
        }
        if in_dialog && dialog.is_none() {
            return true;
        }
        let target = Target {
            // Covering a page suspends its input. Replacing the widgets
            // would also discard drafts and the GTK scroll adjustments.
            visit: if in_dialog { active } else { visits.page },
            node,
            generation: item.node.generation,
        };
        let icon = |n| {
            companion
                .nodes
                .get(&n)?
                .image_source
                .as_deref()
                .and_then(api::symbol)
        };
        let mut symbol = icon(node);
        // The picture of a video is its poster.
        #[cfg(feature = "videos")]
        let poster = (kind == Kind::Video)
            .then(|| photos.remove(&node))
            .flatten();
        let mut photo = photos.remove(&node);
        let mut graphic = drawings.remove(&node);
        // The uniform renderer draws each symbol that the package has.
        symbol = symbol.filter(|_| !(cfg!(feature = "uniform") && graphic.is_some()));
        let clips = scene.row::<exact_scene::ClipRect>(node).is_some();
        let row = lines.and_then(|rows| rows.get(&node)).copied();
        let mut group = false;
        let mut passive = false;
        let mut widens = false;
        let mut in_button = false;
        let mut port = None;
        // The box that holds a fixed box is the first that can move it.
        let above = |id| fixed(id).map_or(scene.parent(id), |f| f.holder().filter(|_| !f.pinned));
        let pinned = fixed(node).is_some_and(|f| f.pinned);
        let mut ancestor = above(node);
        let root = companion.menu_root(node);
        // The window lifts an open dialog out of the boxes around it.
        let card = top.filter(|_| in_dialog);
        // An svg and a box with a gesture play nothing else.
        let visible = (meta.motion.as_ref().filter(|_| MOTION)).and_then(|m| m.visible);
        let motion = if MOTION && kind != Kind::Svg && !meta.has_gesture {
            meta.motion.take().filter(|m| m.plays())
        } else {
            None
        };
        let mut moving =
            meta.has_gesture || meta.height_owner || root || motion.is_some() || in_dialog;
        let mut in_port = false;
        let mut top = item.node.y;
        let mut sticky = None;
        while let Some(id) =
            ancestor.filter(|&id| !pane_root && Some(id) != card && Some(id) != pane)
        {
            if companion.menu_root(id) {
                moving = true;
                break;
            }
            moving |= companion
                .nodes
                .get(&id)
                .is_some_and(|m| m.has_gesture || m.height_owner)
                || movers.contains(&id);
            if scene
                .item(id)
                .is_some_and(|a| a.node.flags & flag::SCROLLS != 0)
            {
                in_port = true;
                if meta.sticky {
                    if let Some(&(owner, _, _, _, _)) = groups.get(&id) {
                        let parent = scene.parent(node).and_then(|p| scene.item(p)).unwrap();
                        let travel = (parent.node.height - item.node.y - item.node.height).max(0.);
                        sticky = Some(scroll::Sticky { owner, top, travel });
                    }
                }
                break;
            }
            if let Some(a) = scene.item(id) {
                let parent_kind = Kind::of(a.node.kind);
                moving |= parent_kind == Some(Kind::Pressable)
                    || (CANVASES && parent_kind == Some(Kind::Canvas));
                top += a.node.y;
            }
            ancestor = above(id);
        }
        // A widget of its own keeps it out of the content that scrolls.
        let lifted = fixed(node).is_some();
        let around = fixed(node).and_then(|f| {
            let past = f.path.len() - usize::from(!f.pinned);
            let path = f.path[..past].iter().copied();
            let path = path.take_while(|&id| Some(id) != card);
            let named = |node| {
                Some(Target {
                    node,
                    generation: scene.item(node)?.node.generation,
                    ..target
                })
            };
            #[cfg(feature = "context-menus")]
            let nearest = |hears: fn(&exact_core_engine::TerminalNodeMeta) -> bool| {
                let mut path = path.clone();
                named(path.find(|&id| companion.node(id).is_some_and(hears))?)
            };
            let around = Around {
                #[cfg(feature = "commands")]
                pointer: (!layers::hears_pointer(&meta))
                    .then(|| nearest(layers::hears_pointer))
                    .flatten()
                    .and_then(|t| Some((t, companion.node(t.node)?.pointer))),
                #[cfg(feature = "commands")]
                captures: path
                    .clone()
                    .any(|id| companion.node(id).is_some_and(|m| m.pointer.captures)),
                #[cfg(feature = "context-menus")]
                context: nearest(layers::asks_context),
                hovers: path
                    .clone()
                    .filter_map(|id| {
                        let meta = companion.node(id)?;
                        (meta.has_hover).then_some((named(id)?, layers::crosses(meta)))
                    })
                    .collect(),
                looks: path
                    .clone()
                    .filter(|id| owners.contains(id) || paint::hover_paints(scene, companion, *id))
                    .filter_map(named)
                    .collect(),
            };
            around.hears().then(|| Box::new(around))
        });
        let hovered = paint::hover_paints(scene, companion, node);
        // The widget of the box applies its opacity to everything in it at once. A box whose
        // opacity can change keeps the widget at 1, so that a change rebuilds nothing in it. One
        // that has lost its last child can still hold that child's exit. An image is a box too,
        // and the widget that draws it takes its opacity.
        let pictured = symbol.is_some() || photo.is_some() || graphic.is_some();
        // One without a picture is in the lines of a text, or has no source.
        #[cfg(feature = "uniform")]
        let kind = match kind {
            Kind::Image if !pictured => Kind::Box,
            kind => kind,
        };
        let fades = !whole
            && !pictured
            && matches!(kind, Kind::Box | Kind::Scroll)
            && (MOTION || !item.children.is_empty())
            && (meta.opacity < 1. || meta.opacity_varies);
        blends.set(fades || lifted || in_sidebar.get());
        moving |= hovered || fades || lifted;
        if motion.is_some() || hovered || fades || lifted {
            movers.insert(node);
        }
        // A label that moves, or changes with a state, keeps a widget of its own.
        let labels_move = MOTION
            && item.children.iter().any(|&id| {
                let label = companion.nodes.get(&id);
                label.is_some_and(|m| m.motion.is_some())
            })
            || item
                .children
                .iter()
                .any(|&id| paint::hover_paints(scene, companion, id));
        let raised = scene
            .row::<exact_scene::PaintOrder>(node)
            .is_some_and(|(r, _)| r.rank > 1);
        let background = palette.box_paint(scene, node).filter(|p| {
            whole
                || in_port
                || in_sidebar.get()
                || (CANVASES && kind == Kind::Canvas)
                || kind == Kind::Video
                || material(palette, &meta).is_some()
                || moving
                || (over_world
                    && (p.background_light & 255 != 0 || p.top + p.bottom + p.left + p.right > 0.))
                || matches!(kind, Kind::Pressable | Kind::Button)
                || (raised && p.background_light & 255 == 255 && meta.opacity == 1.)
        });
        let multiline =
            flags & flag::FIELDMULTILINE != 0 || meta.semantic_tag.as_deref() == Some("textarea");
        let mut inner = if whole {
            Inner::read(host, item.node, background)
        } else if kind == Kind::Field {
            companion.insets.get(&node).map(|&text| {
                // The page paints the border below the widget, which has to keep a large hint off it.
                let clip = text::hint_size(&meta).and_then(|_| {
                    let (p, _) = scene.row::<exact_scene::Paint>(node)?;
                    Some([p.top, p.right, p.bottom, p.left].map(|edge| edge.ceil() as i32))
                });
                Box::new(Inner {
                    clip,
                    text,
                    ..Default::default()
                })
            })
        } else {
            None
        };
        #[cfg(feature = "showcase")]
        let region = registry
            .filter(|_| {
                matches!(
                    meta.semantic_tag.as_deref(),
                    Some("remote-surface" | "widget-surface")
                )
            })
            .and_then(|registry| regions::resolve(registry, host.engine, node));
        #[cfg(feature = "showcase")]
        let bound = region.is_some();
        #[cfg(not(feature = "showcase"))]
        let bound = false;
        #[cfg(feature = "transfers")]
        let transfer = drag::Site::read(host.engine, node, kind);
        #[cfg(feature = "transfers")]
        let bound = bound || transfer.is_some();
        #[cfg(feature = "commands")]
        let bound = bound
            || meta
                .test_id
                .as_ref()
                .is_some_and(|name| panes.contains(name));
        // The scene gives a language to texts and fields. A control draws its caption's.
        let spoken = match kind {
            Kind::Button | Kind::Pressable => {
                let mut children = item.children.iter().copied();
                children.find(|&id| scene.row::<Text>(id).is_some())
            }
            _ => Some(node),
        };
        let mut runs = Vec::new();
        let mut line_looks = Vec::new();
        let mut caption = || {
            let mut shown = item.children.iter().filter(|&&id| !scene.display_none(id));
            if let Some(&child) = shown.next() {
                let mut text = String::new();
                let mut parts = inline::Parts::default();
                runs = text::runs(
                    scene,
                    companion,
                    [window, palette],
                    child,
                    &mut text,
                    target.visit,
                    &mut parts,
                    false,
                );
                line_looks = parts.line_looks;
                if shown.next().is_none() && !runs.is_empty() {
                    return text;
                }
            }
            paint::label(scene, node)
        };
        #[cfg(feature = "commands")]
        let mut picker = None;
        #[cfg(feature = "surfaces")]
        let mut drawn = None;
        #[cfg(feature = "videos")]
        let mut video = None;
        let title = match kind {
            #[cfg(feature="commands")]
            Kind::Date | Kind::Time | Kind::File | Kind::Color => {
                let Some(field) = host.engine.picker(node) else {
                    unsupported = Some(kind);
                    return false;
                };
                let title = field.value.clone();
                picker = Some(std::sync::Arc::new(field));
                title
            }
            #[cfg(feature = "providers")]
            Kind::NativeView => String::new(),
            Kind::Text => {
                let mut text = String::new();
                let mut parts = inline::Parts::default();
                runs = text::runs(
                    scene,
                    companion,
                    [window, palette],
                    node,
                    &mut text,
                    target.visit,
                    &mut parts,
                    motion.is_some(),
                );
                if scene.label(node).is_none() {
                    name = if parts.spaces.is_empty() {
                        scene
                            .row::<Text>(node)
                            .map(|(_, raw)| raw.clone())
                            .unwrap_or_else(|| text.clone())
                    } else {
                        inline::spoken(scene, &text, &parts.spaces)
                    };
                }
                if !parts.is_empty() || !parts.line_looks.is_empty() || !parts.links.is_empty() {
                    for part in &mut parts.spaces {
                        if part.space.height > 0. {
                            part.graphic = drawings.remove(&part.node);
                        }
                    }
                    inner.get_or_insert_with(Default::default).parts = parts;
                }
                text
            }
            Kind::Svg if graphic.is_some() => String::new(),
            Kind::Button => {
                if let Some(id) = paint::button_symbol(scene,companion,node) {
                    symbol=icon(id);
                    graphic=drawings.remove(&id);
                } else if let [child]=item.children.as_slice() {
                    symbol=icon(*child);
                    graphic=drawings.remove(child);
                    photo=photos.remove(child);
                }
                caption()
            }
            #[cfg(feature="commands")]
            Kind::Checkbox|Kind::Switch|Kind::Range=>String::new(),
            #[cfg(feature="commands")]
            Kind::Select => {
                delegated.extend(item.children.iter().copied());
                String::new()
            }
            Kind::Pressable
                // Empty strings can leave a text node without a Text row.
                if (!whole || compiled) && !labels_move && paint::single_caption(scene,node) =>
            {
                delegated.extend(item.children.iter().copied());
                let title = caption();
                if name.is_empty() {
                    name = title.clone();
                }
                title
            }
            Kind::Pressable if (whole && !compiled) || labels_move || item.children.len() != 1 || item.children.first().is_some_and(|&id|scene.item(id).is_some_and(|item|Kind::of(item.node.kind)==Some(Kind::Box))) => {
                group = true;
                if name.is_empty() {
                    name = paint::label(scene, node);
                }
                String::new()
            }
            Kind::Pressable => {
                let child = &item.children[0];
                photo = photos.remove(child);
                graphic = drawings.remove(child);
                symbol = icon(*child).filter(|_| !(cfg!(feature = "uniform") && graphic.is_some()));
                delegated.insert(*child);
                if let Some((_, title)) = scene.row::<Text>(*child) {
                    title.clone()
                } else if symbol.is_some() || graphic.is_some() || photo.is_some() {
                    String::new()
                } else {
                    unsupported = Some(kind);
                    return false;
                }
            }
            #[cfg(feature = "surfaces")]
            Kind::Canvas if photo.is_none() => {
                let holds = !item.children.is_empty();
                drawn = surface::Packet::read(host, window, item.node, [holds, clips]);
                if drawn.is_none() {
                    unsupported = Some(kind);
                    return false;
                }
                group = true;
                String::new()
            }
            #[cfg(feature = "canvas-trial")]
            Kind::Canvas if photo.is_some() => {
                group = true;
                String::new()
            }
            #[cfg(feature = "videos")]
            Kind::Video => {
                video = videos.and_then(|videos| {
                    video::Packet::read(host.engine, scene, companion, node, videos)
                });
                let Some(packet) = &mut video else {
                    unsupported = Some(kind);
                    return false;
                };
                packet.poster = poster;
                String::new()
            }
            Kind::Scroll => {
                let extent = scene
                    .row::<exact_scene::ScrollExtent>(node)
                    .map(|(e, _)| (e.width.round() as i32, e.height.round() as i32))
                    .unwrap_or_default();
                let list = host.engine.list_rows(node);
                let program = visits.rows.project(
                    host.engine.plan(),
                    |name| host.engine.slot_by_name(name),
                    list,
                    extent.1,
                );
                compiled |= program.is_some();
                let opens = host.engine.display_opens_at_end(node);
                // Only a sideways `scroll` opens at its end. The engine names no axis for one
                // that nothing reads.
                let across = host.engine.reports_scroll_x(node) || opens && list.is_none();
                let leftward = flags & flag::LAYOUTRTL != 0;
                port = Some(Port {
                    extent,
                    hide_bars: flags & flag::SCROLLBARHIDDEN != 0,
                    leftward,
                    quiet: if observed && host.engine.scroll_moves_observers(node) {
                        None
                    } else {
                        host.engine.scroll_quiet_interval(node)
                    },
                    across,
                    end: End {
                        opens,
                        follows: list.is_some_and(|list| list.end_slack > 0.),
                        contains: host.engine.contains_scroll(node),
                        #[cfg(feature = "gtk-refresh")]
                        pull: host.engine.pull_state(node),
                        page: if across { rect.w } else { rect.h },
                    },
                    joins_press: host.joins_press,
                    pictured: images.iter().any(|row| row.kind != 2),
                    program,
                    rows: list.and_then(|_| {
                        reserve_list(&mut controls, item.children.len());
                        Some(Box::new(scroll::MountedRows {
                            bounds: scroll::mounted_rows(
                                scene,
                                &item.children,
                                host.engine.port_rows(node),
                                across,
                                across && leftward,
                            )?,
                            shift: host.engine.display_list_shift(node)?,
                        }))
                    }),
                    snap: scroll::stops(scene, companion, node),
                });
                group = true;
                String::new()
            }
            #[cfg(feature = "reader")]
            Kind::WebView => String::new(),
            Kind::Progress => String::new(),
            Kind::Field => paint::field_value(scene, companion, host.view.typed, node).to_owned(),
            _ if pictured => String::new(),
            Kind::Box if flags & (flag::SCROLLS | flag::EDITABLE) == 0 => {
                passive = meta.semantic_tag.as_deref() != Some("label")
                    && background.is_none()
                    && material(palette, &meta).is_none()
                    && sticky.is_none()
                    && !parts.contains_key(&node)
                    && !meta.height_drag
                    && !meta.has_gesture
                    && motion.is_none()
                    && !hovered
                    && !owners.contains(&node)
                    && meta.tab_index.is_none()
                    && !meta.has_hover
                    && !meta.has_press
                    && !layers::hears_pointer(&meta)
                    && !layers::captures(&meta)
                    && !layers::asks_context(&meta)
                    && around.is_none()
                    && !bound
                    && meta.id.is_none()
                    && meta.live.is_none()
                    && inner.is_none()
                    && (!whole || meta.opacity == 1.)
                    && !(fades && clips);
                // The root holds a page that has to scroll as a whole.
                let holds = pane_root || whole && scene.parent(node).is_none();
                let holds = holds || fades || lifted || meta.anchor_name || row.is_some();
                // Only a box with a role can have actions.
                let plain = role == Role::None || native::structure(role).is_none() && !offers(node);
                // A box without a look of its own still takes the pointer where the element around it
                // does not: outside its button, and in an element that ignores the pointer.
                let outside = || {
                    let mut around = std::iter::successors(Some(node), |&id| scene.parent(id));
                    let button = around.find_map(|id| buttons.get(&id));
                    button.is_some_and(|area| area.intersect(rect) != rect)
                };
                let ignored = || {
                    let around = scene.parent(node).and_then(|id| companion.node(id));
                    around.is_some_and(|around| around.pointer_ignored)
                };
                widens = passive
                    && !meta.pointer_ignored
                    && (!buttons.is_empty() && outside() || ignored());
                passive &= !widens;
                if passive && !holds && plain {
                    return false;
                }
                group = true;
                if meta.has_press && name.is_empty() {
                    name = paint::label(scene, node);
                }
                String::new()
            }
            _ => {
                unsupported = Some(kind);
                return false;
            }
        };
        if !line_looks.is_empty() {
            let parts = &mut inner.get_or_insert_with(Default::default).parts;
            parts.line_looks = line_looks;
        }
        let spills = (MOTION || hovers || fades || widens) && !clips;
        // A box that has lost its last child still holds that child's exit, one with `hover` tells
        // of the pointer over a fixed box in it, and what the window puts elsewhere still inherits
        // from a box without an area.
        let heads = nests && (visible.is_some() || motion.is_some());
        let kept = fades || heads || meta.has_hover || spills && kind == Kind::Box;
        if rect.is_empty() && !(group && kept) {
            return true;
        }
        let mut ancestor = scene.parent(node).filter(|_| !root && !pane_root);
        let mut parent = None;
        let mut inside = Within::Page;
        let mut hidden = authored.state & state::HIDDEN != 0;
        // `aria-disabled` holds for the controls in the element too.
        let mut off = authored.state & state::ARIADISABLED;
        let states = |id| {
            let row = scene.row::<Authored>(id);
            row.map_or(0, |(row, _)| row.state)
        };
        if let Some(icon) = &graphic {
            if name.is_empty() {
                name = icon.label().to_owned();
            }
            hidden |= !matches!(kind, Kind::Pressable | Kind::Button) && name.is_empty();
        }
        if photo.is_some()
            && !(cfg!(feature = "canvas-trial") && group)
            && !matches!(kind, Kind::Pressable | Kind::Button)
        {
            hidden |= name.is_empty();
        }
        let mut offset = dialog.as_ref().filter(|_| !root).map(|d| d.rect);
        if lifted {
            // What hides its authored parent hides it too.
            let around = std::iter::successors(ancestor, |&id| scene.parent(id));
            let around = around.fold(0, |all, id| all | states(id));
            hidden |= around & state::HIDDEN != 0;
            off |= around & state::ARIADISABLED;
            ancestor = above(node).filter(|_| !pane_root);
        }
        let mut above_card = false;
        while let Some(id) = ancestor {
            above_card |= Some(id) == card;
            if let Some(&(owner, origin, concealed, disabled, within)) = groups.get(&id) {
                hidden |= concealed;
                off |= disabled;
                if !above_card {
                    inside = within;
                    parent = Some(owner);
                    offset = Some(origin);
                }
                break;
            }
            hidden |= states(id) & state::HIDDEN != 0;
            off |= states(id) & state::ARIADISABLED;
            if Some(id) == pane {
                break;
            }
            ancestor = scene.parent(id);
        }
        if group {
            let within = match kind {
                Kind::Pressable => Within::Button,
                Kind::Box if meta.has_press && inside == Within::Page => Within::Box,
                _ => inside,
            };
            groups.insert(node, (target, rect, hidden, off, within));
            if kind == Kind::Pressable {
                buttons.insert(node, rect);
            }
            // Shift the port while keeping children relative to its original origin.
            if let Some((_, amount)) = host.nav.expand.iter().find(|(id, _)| *id == node) {
                rect.y -= amount;
                rect.h += amount;
            }
        }
        if let Some(inner) = inner.as_mut().filter(|_| hidden) {
            let words = inner.parts.spans.iter_mut();
            let words = words.filter_map(|span| span.word.as_mut());
            words.for_each(|word| word.hide());
        }
        // The text of a button cannot be selected and has no links and no words with a press, so a
        // press on it reaches the button. In a box with a press, a text with any keeps them.
        if kind == Kind::Text {
            let parts = inner.as_ref().map(|inner| &inner.parts);
            let links = parts.is_some_and(|p| {
                !p.links.is_empty() || p.spans.iter().any(|span| span.word.is_some())
            });
            let own = links || meta.has_press || meta.href.is_some();
            if inside == Within::Button || inside == Within::Box && !own {
                in_button = inside == Within::Button && !meta.pointer_ignored;
                meta.pointer_ignored = true;
                meta.has_press = false;
                if let Some(inner) = &mut inner {
                    inner.parts.links.clear();
                    inner.parts.drop_words();
                }
            } else if let Some(inner) = inner.as_mut().filter(|_| inside == Within::Box) {
                inner.parts.in_press = true;
            }
        }
        if let Some(origin) = offset {
            rect.x -= origin.x;
            rect.y -= origin.y;
        }
        let style_node = native::hover::caption(scene, kind, node);
        let font = scene
            .row::<exact_scene::Font>(style_node)
            .map(|(r, _)| r.size);
        let style_palette = palette.enter(companion, style_node);
        let ink = symbol_ink
            .get(&style_node)
            .map(|pair| style_palette.pick(*pair))
            .or_else(|| style_palette.text_ink(scene, style_node))
            .or_else(|| palette.text_ink(scene, node));
        let style = scene
            .row::<exact_scene::TextStyle>(style_node)
            .map(|(r, _)| *r);
        // `visibility` comes from the element around it, also where the window puts a fixed box
        // elsewhere. In an app that nests nothing, the boxes hide with the widget that holds them.
        let within = (MOTION && nests).then(|| {
            let around = std::iter::successors(scene.parent(node), |&id| scene.parent(id));
            let mut around = around.take_while(|&id| Some(id) != card);
            let has = |id: &u32| {
                let motion = companion.node(*id).and_then(|m| m.motion.as_ref());
                motion.is_some_and(|m| m.plays())
            };
            let id = around.find(has)?;
            Some((id, scene.item(id)?.node.generation))
        });
        let within = within.flatten();
        let menu = layers::Command::read(host, node);
        let resolved = root || meta.popover.is_none() || menu.is_some();
        // A draggable link can lift even without a router.
        #[cfg(feature = "transfers")]
        let routed = routed || transfer.as_ref().is_some_and(|s| s.source.is_some());
        #[cfg(all(feature = "commands", feature = "origin"))]
        let link = host
            .collection_modal
            .and_then(|_| origin::links::Link::read(&meta, scene.header.revision));
        #[cfg(all(feature = "commands", feature = "origin"))]
        let resolved = resolved
            && link
                .as_ref()
                .is_none_or(|l| l.enabled(host.engine.plan(), &addresses));
        #[cfg(all(feature = "commands", feature = "origin"))]
        let routed = routed || link.is_some();
        let mut items = None;
        let keys = {
            use exact_core_engine::recovery::GroupKeys::{Column, Grid, Row};
            let own = || keyed.get_or_init(|| recovery::keyed(scene, companion));
            match role {
                Role::Toolbar | Role::Grid | Role::Radiogroup | Role::Listbox | Role::Tree
                    if own().contains(&node) =>
                {
                    None
                }
                Role::Toolbar if authored.state & state::VERTICAL != 0 => Some(Column),
                Role::Toolbar | Role::Radiogroup => Some(Row),
                Role::Grid => Some(Grid),
                Role::Listbox | Role::Tree => {
                    let rtl = host.engine.is_rtl(node);
                    items = Choices::read(
                        scene,
                        companion,
                        node,
                        rtl,
                        host.engine.list_rows(node).is_some(),
                        host.engine.group_rows(node),
                    )
                    .map(std::sync::Arc::new);
                    items.as_ref().map(|_| Column)
                }
                _ => None,
            }
        };
        let enabled = resolved
            && (!host.inert(node) || group && host.nav.holds_modal(scene, companion, node))
            && flags & flag::DISABLED == 0
            && (routed || meta.href.as_deref().is_none_or(api::web_link) || meta.has_press);
        #[cfg(feature = "gtk-refresh")]
        if let Some(port) = &mut port {
            port.end.pull.pulls &= enabled;
        }
        controls.push(Control {
            palette,
            around,
            #[cfg(all(feature = "providers", not(exact_native)))]
            child: None,
            #[cfg(all(feature = "providers", exact_native))]
            child: scene
                .row::<exact_scene::NativeViewData>(node)
                .map(|(_, data)| data.clone()),
            handle: if meta.height_drag {
                height::resolve(host, node)
            } else {
                None
            },
            menu,
            #[cfg(all(feature = "commands", feature = "origin"))]
            link,
            #[cfg(feature = "commands")]
            picker,
            #[cfg(feature = "commands")]
            files: (kind == Kind::File)
                .then(|| host.engine.file_input(node))
                .flatten(),
            #[cfg(feature = "commands")]
            form: matches!(kind, Kind::Checkbox | Kind::Switch | Kind::Range)
                .then(|| host.engine.form_state(node))
                .flatten()
                .map(|state| {
                    let marks = host.engine.track_marks(scene, companion, node);
                    let marks = marks.map(|(_, marks)| marks).unwrap_or_default();
                    Box::new(forms::Form { state, marks })
                }),
            #[cfg(feature = "commands")]
            choices: exact_core_engine::forms::Choices::read(scene, node).map(std::sync::Arc::new),
            #[cfg(feature = "transfers")]
            transfer,
            #[cfg(feature = "reader")]
            document: documents
                .filter(|_| kind == Kind::WebView)
                .and_then(|d| d.packet(host, active, node, rect.w)),
            #[cfg(feature = "surfaces")]
            drawn,
            #[cfg(feature = "videos")]
            video,
            #[cfg(feature = "showcase")]
            region,
            port,
            sticky,
            pinned,
            material: material(palette, &meta),
            background,
            row,
            inner,
            span: item.node.width,
            target,
            kind,
            rect,
            title,
            runs,
            #[cfg(feature = "uniform")]
            words: uniform::lines(scene, node),
            name,
            description: (meta.described_by.as_ref())
                .map(|ids| describe(node, ids))
                .unwrap_or_default(),
            parent,
            role,
            written: scene.role(node).unwrap_or(Role::None),
            keys,
            items,
            symbol,
            // On a scroller the flag says where its content starts.
            rtl: match keys {
                Some(_) => host.engine.is_rtl(node),
                None => flags & flag::LAYOUTRTL != 0,
            },
            graphic,
            photo,
            hidden,
            // The widget stays when the buttons that it names come and go.
            acts: acts
                && matches!(kind, Kind::Button | Kind::Pressable)
                && companion.names_actions(host.engine, node),
            apart: apart && meta.href.is_some(),
            multiline,
            state: authored.state | off,
            value: authored.value,
            enabled,
            group,
            passive,
            in_button,
            modal: in_dialog,
            #[cfg(feature = "custom-sidebar")]
            sidebar: in_sidebar.get(),
            font,
            ink,
            language: spoken.map_or_else(Default::default, |id| text::language(scene, id)),
            style,
            meta,
            motion: match motion.map(|m| {
                let plan = host.engine.plan();
                motion::Motion::read(*m, plan, scene, companion, node, skip, zero)
            }) {
                Some(Ok(motion)) => {
                    let address = || host.engine.exit_address(node, item.node.generation);
                    Some(motion.place(scene, companion, node, address))
                }
                Some(Err(why)) => {
                    unread.get_or_insert(why);
                    None
                }
                None => (visible.is_some() || within.is_some())
                    .then(|| Box::new(motion::Motion::still(visible))),
            }
            .map(|motion| motion.inside(within, nests)),
            hover: native::hover::Hover::read(
                scene,
                companion,
                palette,
                node,
                style_node,
                owners.contains(&node),
            ),
            // What moves in a box, or leaves it, is cut off only where the app asks for that.
            spills: if kind == Kind::Text { !clips } else { spills },
            fades,
        });
        true
    };
    let mut scratch = HashMap::new();
    // While the engine projects positions, the entire plan is passive views
    // with style bindings only (LLP 1190 C9.2). No GTK controls can occur.
    let positions = host.engine.presentation_offsets();
    let rows = positions.map_or(&[][..], |(_, rows)| rows);
    let effects = paint::Effects::rows(rows, &mut scratch);
    let batch = rows.len() <= MAX_MOVING && ground.is_none();
    let mut staged = paint::paint_with::<true>(
        &host.view,
        host.sampling,
        host.nav,
        palette,
        Some(ground.unwrap_or_else(|| host.ground(palette))),
        Vec::new(),
        &mut paint::Scoped {
            composes: whole && positions.is_none(),
            blends: &blends,
            #[cfg(feature = "custom-sidebar")]
            sidebar: &in_sidebar,
            delegate: |id, kind, rect, palette| {
                positions.is_none() && native(id, kind, rect, palette)
            },
        },
        batch.then_some(&mut *fills),
        &|id| effects.get(id),
        #[cfg(feature = "motion-ends")]
        &[],
        None,
        Default::default(),
    );
    if !fills.is_empty() {
        limit_fills(&mut staged.frame, fills);
    }
    if canvas.is_some() {
        return Err("world requires one full-window canvas".into());
    }
    if let Some(why) = unread {
        return Err(why);
    }
    if let Some(kind) = unsupported {
        return Err(format!("Linux cannot present {kind:?}"));
    }
    if top.is_some() && dialog.is_none() {
        return Err("missing active dialog".into());
    }
    // Alert actions must stay legible even if the authored button row is narrower
    // than its labels at the user's text size. Give each action a full row.
    if let Some(modal) = dialog.as_mut().filter(|d| d.alert) {
        let width = (host.view.size.0 as i32 - 56).clamp(160, 360);
        let mut y = 0;
        for c in controls
            .iter_mut()
            .filter(|c| c.modal && c.parent.is_none() && !companion.menu_root(c.target.node))
        {
            c.rect = Rect {
                x: 0,
                y,
                w: width,
                h: c.rect.h.max(36),
            };
            y += c.rect.h + 6;
        }
        modal.rect.w = width;
        modal.rect.h = (y - 6).max(0);
    }
    Ok((staged, controls, dialog))
}
