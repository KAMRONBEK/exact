use super::*;

/// The open dialogs' nodes, in the order they were opened.
pub(crate) fn open_dialogs(companion: &TerminalCompanion) -> impl Iterator<Item = u32> + '_ {
    let open = companion.open_modals.iter();
    open.filter_map(|id| companion.dialog(id))
}

pub(super) fn paint_surface(
    view: &View<'_>,
    surface: Option<Surface>,
    native: &mut impl Native,
) -> Painted {
    let palette = Palette {
        dark: surface.is_some_and(|s| s.dark),
        ..Palette::default()
    };
    paint_with::<false>(
        view,
        #[cfg(feature = "smooth-view-pictures")]
        crate::frame::Sampling::Smooth,
        #[cfg(not(feature = "smooth-view-pictures"))]
        Default::default(),
        &Navigation::read(view.snapshot, view.companion, palette),
        palette,
        None,
        Vec::new(),
        native,
        None,
        &|_| Effect::default(),
        #[cfg(feature = "motion-ends")]
        &[],
        None,
        surface,
    )
}

#[derive(Clone, Copy, Default)]
pub(super) struct Facts<'a> {
    pub meta: Option<&'a TerminalNodeMeta>,
    pub fill: Option<&'a Paint>,
    pub clip: Option<&'a ClipRect>,
    pub authored: bool,
    pub ink: bool,
}

// Mount order and paint order can run in opposite directions.
// Bound scratch space by the number of live nodes, even after a long session.
pub(super) struct Index<'a>(u32, Vec<Facts<'a>>);

impl<'a> Index<'a> {
    pub(super) fn get(&self, key: u32) -> Option<&Facts<'a>> {
        self.1.get(key.wrapping_sub(self.0) as usize)
    }
}

fn facts<'a>(view: &View<'a>, id: u32) -> Index<'a> {
    let scene = view.snapshot;
    let count = scene.node_count();
    if count < 256 || view.companion.nodes.len() < count / 4 {
        return Index(0, Vec::new());
    }
    // Replacing a list can put the whole new batch above the live count.
    // Slide the same bounded interval to the newest companion entries.
    let base = if id as usize > count {
        view.companion
            .nodes
            .last_key_value()
            .map_or(0, |(&last, _)| last.saturating_sub(count as u32))
    } else {
        0
    };
    let mut rows = vec![Facts::default(); count + 1];
    for (&key, value) in &view.companion.nodes {
        if let Some(row) = rows.get_mut(key.wrapping_sub(base) as usize) {
            row.meta = Some(value);
        }
    }
    for (fill, _) in scene.rows::<Paint>().values() {
        if let Some(row) = rows.get_mut(fill.node.wrapping_sub(base) as usize) {
            row.fill = Some(fill);
        }
    }
    for (clip, _) in scene.rows::<ClipRect>().values() {
        if let Some(row) = rows.get_mut(clip.node.wrapping_sub(base) as usize) {
            row.clip = Some(clip);
        }
    }
    for (a, _) in scene.rows::<Authored>().values() {
        if let Some(row) = rows.get_mut(a.node.wrapping_sub(base) as usize) {
            row.authored = true;
        }
    }
    for (ink, _) in scene.rows::<TextColour>().values() {
        if let Some(row) = rows.get_mut(ink.node.wrapping_sub(base) as usize) {
            row.ink = true;
        }
    }
    Index(base, rows)
}

/// Tells a delegate that shows the boxes itself which come next.
fn lift<const HARDWARE: bool>(
    frame: &mut Frame,
    boxes: &[(u32, (f32, f32))],
    batch: &mut Option<&mut Vec<Quad>>,
    native: &mut impl Native,
) {
    if native.composes() {
        finish::<HARDWARE>(frame, batch, native);
        native.lift(frame, boxes);
    }
}

/// The visible part of the rectangle that an action named in its source, or where it last showed.
/// A range of text that left the view has no place.
pub fn part_of_source(
    command: &exact_core_engine::terminal_menus::Command,
    source: Rect,
    visible: Rect,
) -> Option<Rect> {
    let [x, y, w, h] = command.part?;
    let (x, y) = (source.x as f32 + x, source.y as f32 + y);
    let (left, top) = (x.floor(), y.floor());
    // Rounding to the nearest edges can leave nothing of a small part.
    let parts = [
        Rect::snap(x, y, w, h),
        Rect::snap(left, top, (x + w).ceil() - left, (y + h).ceil() - top),
    ];
    let mut parts = parts.into_iter().map(|part| part.intersect(visible));
    let last = || {
        let shown = command.shown.filter(|_| command.range.is_none());
        shown.map(|[x, y, w, h]| Rect::new(x, y, w, h))
    };
    parts.find(|part| !part.is_empty()).or_else(last)
}

impl Painted {
    pub(crate) fn menu_anchor(
        &self,
        companion: &TerminalCompanion,
        menu: &exact_core_engine::terminal_menus::Binding,
    ) -> Option<Rect> {
        if let Some([x, y, w, h]) = menu.anchor {
            return Some(Rect::new(x, y, w, h));
        }
        let source = || {
            let source = |b: &&(u32, Rect, Rect)| b.0 == menu.opener.node && !b.2.is_empty();
            self.anchors.iter().find(source)
        };
        if let Some(command) = menu.command.filter(|c| c.part.is_some()) {
            let &(_, rect, visible) = source()?;
            return part_of_source(&command, rect, visible);
        }
        let panel = companion.panel(menu.root.node);
        let named = companion.anchor(menu.root.node);
        let named = named.and_then(|id| self.anchors.iter().find(|b| b.0 == id && !b.2.is_empty()));
        if named.is_some() || panel.is_some() && companion.anchored(menu.root.node) {
            return named.map(|b| b.1);
        }
        // The source of an action need not be a control.
        if menu.command.is_some() {
            return source().map(|b| b.1);
        }
        let button = self.controls.iter().find(|c| {
            c.node == menu.opener.node && (panel.is_none() || !c.rect.intersect(c.clip).is_empty())
        });
        button.map(|c| c.rect)
    }

    fn empty(frame: Frame) -> Self {
        Self {
            frame,
            controls: Vec::new(),
            #[cfg(feature = "toggles")]
            labels: Vec::new(),
            scrollers: Vec::new(),
            #[cfg(feature = "poses")]
            posed: Vec::new(),
            #[cfg(feature = "pointing")]
            hovers: Vec::new(),
            #[cfg(feature = "pointer-events")]
            pointers: Vec::new(),
            #[cfg(feature = "places")]
            places: Vec::new(),
            anchors: Vec::new(),
            #[cfg(feature = "native-fields")]
            covers: None,
            #[cfg(feature = "pages")]
            pages: Vec::new(),
            #[cfg(feature = "desktop-video")]
            video: None,
            #[cfg(feature = "dialogs")]
            card: None,
            visited: 0,
            rows: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowTarget {
    Bitmap,
    Quads,
    Composed,
}

pub(crate) fn paint_static<const HARDWARE: bool>(
    view: &View<'_>,
    sampling: crate::frame::Sampling,
    navigation: &Navigation,
    palette: Palette,
    pixels: Vec<u32>,
    quads: Option<&mut Vec<Quad>>,
    previous: Option<&Painted>,
) -> Painted {
    paint_rows::<HARDWARE>(
        view,
        sampling,
        navigation,
        palette,
        pixels,
        &mut |_, _, _| false,
        quads,
        previous,
    )
}

pub(crate) fn paint_with<const HARDWARE: bool>(
    view: &View<'_>,
    sampling: crate::frame::Sampling,
    navigation: &Navigation,
    palette: Palette,
    mut base: Option<Frame>,
    pixels: Vec<u32>,
    native: &mut impl Native,
    mut batch: Option<&mut Vec<Quad>>,
    effect: &impl Fn(u32) -> Effect,
    #[cfg(feature = "motion-ends")] exits: &[crate::host::motion::exits::Leaving],
    previous: Option<&Painted>,
    presentation: Option<Surface>,
) -> Painted {
    let bounds = Rect::new(0, 0, view.size.0 as i32, view.size.1 as i32);
    let surface = native.grid().rect(bounds);
    let mut frame = Frame {
        width: surface.w as u32,
        height: surface.h as u32,
        pixels,
        #[cfg(feature = "drawn-tiles")]
        drawn: Default::default(),
    };
    let full = base.is_none();
    if let Some(quads) = &mut batch {
        quads.clear();
        // A fallback to pixels replays this ground before the other fills.
        if !native.records() && (palette.dark || palette.contrast().is_some()) {
            quads.push(Quad {
                rect: surface,
                clip: surface,
                radius: 0,
                glyph: None,
                rgba: palette.canvas(),
            });
        }
    }
    if batch.is_none() || native.records() {
        match base.take() {
            Some(base) => frame = base,
            None => ground(&mut frame, palette.ground()),
        }
    }
    let spare = previous.and_then(|old| old.rows.as_ref());
    let controls = spare.map(|run| std::mem::take(&mut *run.spare.lock().unwrap()));
    let menus = || {
        view.menus
            .into_iter()
            .flat_map(|m| m.layers())
            .filter(|b| !cfg!(feature = "status-item") || !view.companion.system_menu(b.root.node))
    };
    let named = menus().flat_map(|m| {
        let source = m.command.map(|_| m.opener.node);
        view.companion.anchor(m.root.node).into_iter().chain(source)
    });
    let mut out = Painted::empty(frame);
    out.controls = controls.unwrap_or_default();
    out.anchors = named
        .map(|b| (b, Rect::default(), Rect::default()))
        .collect();
    let whole = Inherited {
        sampling,
        palette,
        #[cfg(feature = "line-looks")]
        page: palette,
        surface: presentation,
        moving: native.composes(),
        #[cfg(feature = "poses")]
        posed: false,
        origin: (0.0, 0.0),
        #[cfg(feature = "pointing")]
        edges: (None, 0.0),
        clip: Clip::to(bounds),
        ink: None,
        alpha: 255,
    };
    let scene = view.snapshot;
    // A covered page or a retained scroll can leave almost the whole scene unvisited.
    // Delay the index until the walk has reached enough nodes to pay for it.
    let index = std::cell::OnceCell::new();
    let after = (scene.node_count() / 8).max(128);
    let mut visited = 0;
    let mut fills = scene.rows::<Paint>().iter().peekable();
    let sample = &mut |id: u32| {
        visited += 1;
        if visited == after {
            index.get_or_init(|| facts(view, id));
        }
        if let Some(row) = index.get().and_then(|rows| rows.get(id)) {
            return (effect(id), row.fill);
        }
        // Leave a mismatched row for a later node in the walk.
        let paint = fills
            .next_if(|(&key, _)| key == u64::from(id))
            .map(|(_, row)| row)
            .or_else(|| scene.row::<Paint>(id));
        (effect(id), paint.map(|r| &r.0))
    };
    #[cfg(feature = "custom-sidebar")]
    let aside = view
        .sidebar_host
        .and_then(|_| view.companion.custom_sidebar());
    #[cfg(feature = "custom-sidebar")]
    let main_offset = match (view.sidebar_host, aside) {
        (Some(sidebar), Some(_)) if !sidebar.separated => {
            (sidebar.width as i32).min(view.size.0 as i32)
        }
        _ => 0,
    };
    #[cfg(feature = "custom-sidebar")]
    let main_from = if main_offset > 0 {
        Inherited {
            origin: (main_offset as f32, 0.0),
            clip: Clip::to(Rect::new(
                main_offset,
                0,
                (view.size.0 as i32 - main_offset).max(0),
                view.size.1 as i32,
            )),
            ..whole
        }
    } else {
        whole
    };
    #[cfg(not(feature = "custom-sidebar"))]
    let main_from = whole;
    lift::<HARDWARE>(&mut out.frame, &[], &mut batch, native);
    for &root in scene.roots() {
        node::<HARDWARE>(
            view,
            &mut out,
            root,
            main_from,
            false,
            navigation,
            native,
            &mut batch,
            &index,
            sample,
            #[cfg(feature = "motion-ends")]
            exits,
            previous,
        );
    }
    #[cfg(feature = "custom-sidebar")]
    if let (Some(sidebar), Some(aside_id)) = (view.sidebar_host, aside) {
        if sidebar.width > 0 {
            let sw = sidebar.width as i32;
            let sh = if sidebar.height > 0 {
                sidebar.height as i32
            } else {
                view.size.1 as i32
            };
            if !sidebar.separated {
                let grid = native.grid();
                let pane_w = (sw - 1).max(0);
                let divider = if palette.dark {
                    0x3838_3eff
                } else {
                    0xe0e0_e0ff
                };
                let pane_rect = grid.rect(Rect::new(0, 0, pane_w, sh));
                let div_rect = grid.rect(Rect::new(pane_w, 0, 1, sh));
                finish::<HARDWARE>(&mut out.frame, &mut batch, native);
                if pane_w > 0 {
                    // Clear to transparent black (0x00000000) so Windows 11 DWM Mica shows through.
                    out.frame.clear(pane_rect, SQUARE, Clip::to(pane_rect));
                }
                out.frame
                    .fill(div_rect, SQUARE, Clip::to(div_rect), divider);
                let sidebar_from = Inherited {
                    palette: palette.at(scene, view.companion, scene.parent(aside_id)),
                    origin: (0.0, 0.0),
                    clip: Clip::to(Rect::new(0, 0, pane_w, sh)),
                    ..whole
                };
                node::<HARDWARE>(
                    view,
                    &mut out,
                    aside_id,
                    sidebar_from,
                    true,
                    navigation,
                    native,
                    &mut batch,
                    &index,
                    sample,
                    #[cfg(feature = "motion-ends")]
                    exits,
                    None,
                );
            } else if native.separates_sidebar() {
                // The host draws the pane, so its pixels go nowhere. Its controls and scrollers
                // still take input with those of the page. Their boxes start at the pane's corner.
                let page = std::mem::replace(&mut out.frame, Frame::new(0, 0, 0));
                let sidebar_from = Inherited {
                    palette: palette.at(scene, view.companion, scene.parent(aside_id)),
                    origin: (0.0, 0.0),
                    clip: Clip::to(Rect::new(0, 0, sw, sh)),
                    ..whole
                };
                native.set_sidebar(true);
                node::<HARDWARE>(
                    view,
                    &mut out,
                    aside_id,
                    sidebar_from,
                    true,
                    navigation,
                    native,
                    &mut None,
                    &index,
                    sample,
                    #[cfg(feature = "motion-ends")]
                    exits,
                    None,
                );
                native.set_sidebar(false);
                out.frame = page;
            }
        }
    }
    let dialogs = open_dialogs(view.companion).map(|id| (id, None));
    let menus = menus().map(|m| (m.root.node, Some(m)));
    for (id, menu) in dialogs.chain(menus) {
        let Some(item) = scene.item(id) else {
            if menu.is_some() {
                break;
            }
            continue;
        };
        let record = item.node;
        let (x, y) = if menu.is_some_and(|m| view.companion.centred(m)) {
            let middle = |all: i32, own: f32| ((all as f32 - own) / 2.).max(0.).round();
            (
                middle(bounds.w, record.width),
                middle(bounds.h, record.height),
            )
        } else if let Some(menu) = menu {
            let opener = menu.opener.node;
            let r = match out.menu_anchor(view.companion, menu) {
                Some(anchor) => anchor,
                // A GTK window places the panel, and closes it if its anchor is out of view.
                None if cfg!(feature = "desktop")
                    && (view.companion.panel(id).is_some()
                        || cfg!(feature = "popover-commands") && menu.command.is_some()) =>
                {
                    Rect::default()
                }
                None if view.companion.panel(id).is_some() => continue,
                // A menu lifted above a folded pane keeps its projected anchor.
                None if scene.parent(id).is_none() && scene.navigation_covered(opener) => {
                    let Some((x, y, w, h)) = scene.window_frame(opener) else {
                        break;
                    };
                    Rect::snap(x, y, w, h)
                }
                None => break,
            };
            let size = [record.width.round() as i32, record.height.round() as i32];
            let (x, y) = menu.place([r.x, r.y, r.w, r.h], size, view.size);
            (x as f32, y as f32)
        } else {
            // An open dialog takes input, dims the frame and centres its box.
            #[cfg(windows)]
            native.cover_selection(surface);
            out.controls.clear();
            #[cfg(feature = "toggles")]
            out.labels.clear();
            out.scrollers.clear();
            #[cfg(feature = "poses")]
            out.posed.clear();
            #[cfg(feature = "pointing")]
            out.hovers.clear();
            #[cfg(feature = "pointer-events")]
            out.pointers.clear();
            #[cfg(feature = "places")]
            out.places.clear();
            finish::<HARDWARE>(&mut out.frame, &mut batch, native);
            if native.presents(id) {
                continue;
            }
            let own = palette.at(scene, view.companion, Some(id));
            let veil = veil(view, id, own, |radius| {
                native.blur_backdrop(&mut out.frame, radius);
            });
            if veil.is_none() || !native.veils() {
                let wash = veil.unwrap_or(SCRIM);
                out.frame.fill(surface, SQUARE, Clip::to(surface), wash);
            }
            #[cfg(feature = "pages")]
            pages::retire(&mut out.pages);
            #[cfg(feature = "desktop-video")]
            if let Some(video) = &mut out.video {
                video.covered = true;
            }
            #[cfg(feature = "dialogs")]
            {
                let parts =
                    card::draw::<HARDWARE>(view, &mut out, &record, own, &mut batch, native);
                lift::<HARDWARE>(&mut out.frame, &parts, &mut batch, native);
                for (id, (x, y)) in parts {
                    let at = scene.item(id).map_or((0., 0.), |i| (i.node.x, i.node.y));
                    let from = Inherited {
                        palette: palette.at(scene, view.companion, scene.parent(id)),
                        origin: (x - at.0, y - at.1),
                        ..whole
                    };
                    node::<HARDWARE>(
                        view,
                        &mut out,
                        id,
                        from,
                        true,
                        navigation,
                        native,
                        &mut batch,
                        &index,
                        sample,
                        #[cfg(feature = "motion-ends")]
                        exits,
                        None,
                    );
                }
                continue;
            }
            #[cfg(not(feature = "dialogs"))]
            {
                let centre =
                    |side: u32, length: f32| ((side as f32 - length) / 2.0).max(0.0).round();
                (
                    centre(view.size.0, record.width),
                    centre(view.size.1, record.height),
                )
            }
        };
        #[cfg(feature = "dialogs")]
        if view.companion.panel(id).is_some_and(|p| p.default_surface) && !scene.display_none(id) {
            finish::<HARDWARE>(&mut out.frame, &mut batch, native);
            let rect = Rect::snap(x, y, record.width, record.height);
            #[cfg(any(feature = "native-fields", feature = "desktop-video"))]
            out.cover_native(rect);
            #[cfg(windows)]
            native.cover_selection(native.grid().rect(rect));
            card::surface(
                &mut out.frame,
                native.grid(),
                rect,
                palette.at(scene, view.companion, Some(id)),
            );
        }
        lift::<HARDWARE>(&mut out.frame, &[(id, (x, y))], &mut batch, native);
        let from = Inherited {
            palette: palette.at(scene, view.companion, scene.parent(id)),
            origin: (x - record.x, y - record.y),
            ..whole
        };
        node::<HARDWARE>(
            view,
            &mut out,
            id,
            from,
            true,
            navigation,
            native,
            &mut batch,
            &index,
            sample,
            #[cfg(feature = "motion-ends")]
            exits,
            None,
        );
    }
    if native.records() {
        finish::<HARDWARE>(&mut out.frame, &mut batch, native);
    } else if let Some(quads) = batch {
        if HARDWARE && (!quads.is_empty() || native.pending()) {
            // The device clears its own target. A previous CPU frame can retire.
            out.frame.pixels = Vec::new();
        } else if let Some(base) = base.take() {
            out.frame = base;
        } else {
            ground(&mut out.frame, palette.ground());
        }
    }
    if full && !out.frame.pixels.is_empty() {
        out.frame.materialize();
    }
    out
}

#[cfg(feature = "motion-ends")]
pub(super) fn draw_exit<const HARDWARE: bool>(
    view: &View<'_>,
    out: &mut Painted,
    l: &crate::host::motion::exits::Leaving,
    below: Inherited,
    native: &mut impl Native,
    batch: &mut Option<&mut Vec<Quad>>,
) {
    let picture = &l.picture;
    let old = View {
        snapshot: &picture.scene,
        companion: &picture.companion,
        pictures: &picture.pictures,
        #[cfg(feature = "artwork")]
        artwork: view.artwork.map(|(art, _)| (art, &picture.drawings)),
        focus: None,
        caret: None,
        menus: None,
        ..*view
    };
    let mut sample = |node| {
        let effect = if node == l.id {
            l.effect
        } else {
            picture.effects.get(&node).copied().unwrap_or_default()
        };
        (effect, old.snapshot.row::<Paint>(node).map(|r| &r.0))
    };
    // Paint over the live frame and its native windows, but keep every target local.
    let mut swap_output = |scratch: &mut Painted| {
        std::mem::swap(&mut out.frame, &mut scratch.frame);
        #[cfg(feature = "native-fields")]
        std::mem::swap(&mut out.covers, &mut scratch.covers);
        #[cfg(feature = "pages")]
        std::mem::swap(&mut out.pages, &mut scratch.pages);
        #[cfg(feature = "desktop-video")]
        std::mem::swap(&mut out.video, &mut scratch.video);
    };
    let mut scratch = Painted::empty(Frame::new(0, 0, 0));
    swap_output(&mut scratch);
    #[cfg(feature = "drawn-elsewhere")]
    native.leaves(Some(l));
    node::<HARDWARE>(
        &old,
        &mut scratch,
        l.id,
        below,
        false,
        &picture.navigation,
        native,
        batch,
        &Default::default(),
        &mut sample,
        &[],
        None,
    );
    #[cfg(feature = "drawn-elsewhere")]
    native.leaves(None);
    swap_output(&mut scratch);
}

/// The picture that a node shows. A video shows its poster, and `image_source` names the movie.
pub(crate) fn still<'a>(
    _page: &'a TerminalCompanion,
    _id: &u32,
    meta: &'a TerminalNodeMeta,
) -> Option<&'a str> {
    #[cfg(feature = "video-feed")]
    if let Some(video) = _page.videos.get(_id) {
        return video.poster.as_deref();
    }
    meta.image_source.as_deref()
}
