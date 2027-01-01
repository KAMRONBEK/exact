//! A drag belongs to the window, so scrolling can retire the original grip.
use super::*;
use exact_core_engine::ReorderPart as Part;
use exact_motion::{
    gesture::{
        GestureProgramEvent as Event, PointerPhase as Contact, ReorderHandleDesc,
        ReorderKeyDir as Direction, ReorderListDesc, ReorderPhase as Phase, ReorderSession,
        ReorderSlot, ReorderStepAction as Step, REORDER_AUTOSCROLL_MAX_DT, REORDER_SLOP_MIN,
    },
    Engine,
};
use gtk4::Overlay;

pub(super) struct Mount {
    pub target: Target,
    pub rect: crate::Rect,
    pub name: String,
    pub opacity: f64,
    pub widget: Widget,
    pub part: Part,
}

pub(super) type Update = Box<dyn Fn(Vec<Mount>, Receipt)>;
type State = Rc<RefCell<Board>>;

struct Board {
    root: Overlay,
    layer: Fixed,
    copy: gtk4::Picture,
    last: f64,
    ticking: bool,
    dirty: bool,
    tx: Sender<Action>,
    receipt: Receipt,
    mounts: HashMap<u64, Mount>,
    buttons: HashMap<u64, Button>,
    session: ReorderSession,
    engine: Engine,
    origin: std::time::Instant,
}

impl Board {
    fn now(&self) -> f64 {
        self.origin.elapsed().as_secs_f64()
    }

    fn lists(&self) -> (Vec<ReorderListDesc>, Vec<ReorderHandleDesc>) {
        let mut lists = Vec::new();
        let mut handles = Vec::new();
        let mut rows: HashMap<u64, Vec<ReorderSlot>> = HashMap::new();
        for (&node, m) in &self.mounts {
            match &m.part {
                Part::List {
                    id,
                    count,
                    first_y,
                    group,
                    ..
                } => {
                    let Some(port) = m.widget.downcast_ref::<gtk4::ScrolledWindow>() else {
                        continue;
                    };
                    let Some(rect) = port.compute_bounds(&self.root) else {
                        continue;
                    };
                    let axis = port.vadjustment();
                    let mut left = rect.x();
                    let mut top = rect.y();
                    let mut bottom = top + rect.height();
                    let mut right = left + rect.width();
                    let mut cur = port.parent();
                    while let Some(parent) = cur {
                        if parent.is::<gtk4::ScrolledWindow>() || parent == self.root {
                            if let Some(clip) = parent.compute_bounds(&self.root) {
                                left = left.max(clip.x());
                                top = top.max(clip.y());
                                right = right.min(clip.x() + clip.width());
                                bottom = bottom.min(clip.y() + clip.height());
                            }
                        }
                        if parent == self.root {
                            break;
                        }
                        cur = parent.parent();
                    }
                    lists.push(ReorderListDesc {
                        list_node: node,
                        list_id: id.clone(),
                        group: (!group.is_empty()).then(|| group.clone()),
                        document_x: rect.x().into(),
                        top_clip: (top - rect.y()).into(),
                        viewport_origin: [left.into(), top.into()],
                        viewport_size: [
                            (right - left).max(0.).into(),
                            (bottom - top).max(0.).into(),
                        ],
                        scroll_y: axis.value(),
                        max_scroll_y: (axis.upper() - axis.page_size()).max(0.),
                        content_extent: axis.upper(),
                        total_count: *count as usize,
                        first_y: (*first_y).into(),
                        slots: Vec::new(),
                        several: false,
                        ..Default::default()
                    });
                }
                Part::Handle {
                    list,
                    row,
                    disabled,
                    ..
                } => handles.push(ReorderHandleDesc {
                    handle_node: node,
                    row_node: u64::from(*row),
                    list_node: u64::from(*list),
                    disabled: *disabled || !m.widget.is_sensitive(),
                }),
                Part::Row {
                    list, index, key, ..
                } => {
                    rows.entry(u64::from(*list)).or_default().push(ReorderSlot {
                        row_node: node,
                        logical_index: *index as usize,
                        key: key.clone(),
                        y: m.rect.y.into(),
                        height: m.rect.h.into(),
                        selected: false,
                    });
                }
            }
        }
        // Left and right visit columns in screen order. Scene numbers follow allocation.
        lists.sort_by(|a, b| {
            a.document_x
                .total_cmp(&b.document_x)
                .then(a.viewport_origin[1].total_cmp(&b.viewport_origin[1]))
                .then(a.list_node.cmp(&b.list_node))
        });
        for list in &mut lists {
            list.slots = rows.remove(&list.list_node).unwrap_or_default();
            list.slots.sort_by_key(|slot| slot.logical_index);
        }
        (lists, handles)
    }

    fn sync(&mut self) {
        self.dirty = false;
        let (lists, handles) = self.lists();
        let now = self.now();
        self.session
            .sync_lists(lists, handles, &mut self.engine, now);
    }

    fn send(&self, events: impl IntoIterator<Item = Event>) {
        for event in events {
            if let Event::Commit(c) = event {
                if let Some(dest) = self.mounts.get(&c.node) {
                    let _ = self.tx.send(Action::Gesture(
                        dest.target,
                        self.receipt.deliveries,
                        c.kind,
                    ));
                }
            }
        }
    }

    fn key(&mut self, node: u64, key: gdk::Key) -> glib::Propagation {
        use gdk::Key as K;
        self.sync();
        let now = self.now();
        let events = if self.session.phase() != Phase::KeyActive {
            if key != K::space {
                return glib::Propagation::Proceed;
            }
            self.session.key_begin(node, now, &mut self.engine)
        } else if key == K::Escape {
            self.session.key_cancel(now, &mut self.engine)
        } else if matches!(key, K::space | K::Return | K::KP_Enter) {
            self.session.key_drop(now, &mut self.engine)
        } else {
            let direction = match key {
                K::Up => Direction::Up,
                K::Down => Direction::Down,
                K::Left => Direction::PrevList,
                K::Right => Direction::NextList,
                _ => return glib::Propagation::Proceed,
            };
            self.session.key_step(direction, now, &mut self.engine)
        };
        self.send(events);
        glib::Propagation::Stop
    }

    fn pointer(&mut self, phase: Contact, x: f64, y: f64) -> bool {
        let hit = if phase == Contact::Down {
            let Some(hit) = self.root.pick(x, y, gtk4::PickFlags::DEFAULT) else {
                return false;
            };
            let Some((&node, _)) = self
                .buttons
                .iter()
                .find(|(_, b)| hit == **b || hit.is_ancestor(*b))
            else {
                return false;
            };
            self.sync();
            vec![node]
        } else {
            Vec::new()
        };
        let phase = if phase == Contact::Up
            && (x < 0. || y < 0. || x >= self.root.width() as f64 || y >= self.root.height() as f64)
        {
            Contact::Cancel
        } else {
            phase
        };
        let now = self.now();
        let (claimed, events) = self.session.step_pointer_root(
            1,
            phase,
            x,
            y,
            now,
            &hit,
            REORDER_SLOP_MIN,
            &mut self.engine,
        );
        self.send(events);
        if phase == Contact::Down {
            return self.session.phase() == Phase::Armed;
        }
        claimed
    }

    fn animate(&mut self) {
        if self.dirty {
            self.sync();
        }
        let now = self.now();
        let dt = (now - self.last).clamp(0., REORDER_AUTOSCROLL_MAX_DT);
        self.last = now;
        if let Some(hint) = self.session.autoscroll_hint() {
            if let Some(port) = self
                .mounts
                .get(&hint.list_node)
                .and_then(|m| m.widget.downcast_ref::<gtk4::ScrolledWindow>())
            {
                let axis = port.vadjustment();
                axis.set_value(axis.value() + hint.velocity_dp_s * dt);
                self.session
                    .step_scroll(hint.list_node, axis.value(), now, &mut self.engine);
            }
        }
        let events = self.session.advance(now, &mut self.engine);
        self.send(events);
        if let Some(lift) = self.session.lifted_visual(&self.engine) {
            if !self.copy.is_visible() {
                if let Some(row) = self.mounts.get(&lift.origin_row_node) {
                    let snapshot = super::native::image(&row.widget);
                    self.copy.set_paintable(Some(&snapshot));
                    self.copy.set_visible(true);
                }
            }
            let [left, top, w, h] = lift.origin_rect;
            self.copy
                .set_size_request(w.round() as i32, h.round() as i32);
            self.copy.set_opacity(lift.opacity);
            let transform = gtk4::gsk::Transform::new()
                .translate(&gtk4::graphene::Point::new(
                    (left + lift.dx + w * 0.5) as f32,
                    (top + lift.dy + h * 0.5) as f32,
                ))
                .scale(lift.scale as f32, lift.scale as f32)
                .translate(&gtk4::graphene::Point::new(
                    (-w * 0.5) as f32,
                    (-h * 0.5) as f32,
                ));
            self.layer.set_child_transform(&self.copy, Some(&transform));
        } else if self.copy.is_visible() {
            self.copy.set_visible(false);
            self.copy.set_paintable(None::<&gdk::Paintable>);
        }
        for (&node, m) in &self.mounts {
            if !matches!(m.part, Part::Row { .. }) {
                continue;
            }
            let hidden = self.session.is_row_hidden(node, &self.engine);
            m.widget.set_opacity(if hidden { 0. } else { m.opacity });
            let shift = self.session.sibling_offset(node, &self.engine);
            if let Some(parent) = m.widget.parent().and_downcast::<Fixed>() {
                parent.move_(&m.widget, m.rect.x.into(), f64::from(m.rect.y) + shift);
            }
        }
    }
}

fn schedule(state: &State) {
    let mut board = state.borrow_mut();
    if board.ticking || !board.session.is_active() && board.engine.is_still() {
        return;
    }
    board.ticking = true;
    board.last = board.now();
    let weak = Rc::downgrade(state);
    board.root.add_tick_callback(move |_, _| {
        let Some(state) = weak.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let mut board = state.borrow_mut();
        board.animate();
        if !matches!(board.session.phase(), Phase::Idle | Phase::KeyActive)
            || !board.engine.is_still()
        {
            glib::ControlFlow::Continue
        } else {
            board.ticking = false;
            glib::ControlFlow::Break
        }
    });
}

fn pointer_input(root: &Overlay, state: &State) {
    use gtk4::EventSequenceState::{Claimed, Denied};
    let gesture = gtk4::GestureDrag::new();
    gesture.set_name(Some(native::yields::GRIPS));
    gesture.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let weak = Rc::downgrade(state);
    gesture.connect_drag_begin(move |g, x, y| {
        let Some(state) = weak.upgrade() else { return };
        let armed = state.borrow_mut().pointer(Contact::Down, x, y);
        if !armed {
            g.set_state(Denied);
        }
    });
    let weak = Rc::downgrade(state);
    gesture.connect_drag_update(move |g, dx, dy| {
        let Some(state) = weak.upgrade() else { return };
        let Some((x, y)) = g.start_point() else {
            return;
        };
        let claim = state.borrow_mut().pointer(Contact::Move, x + dx, y + dy);
        if claim {
            g.set_state(Claimed);
            schedule(&state);
        }
    });
    let weak = Rc::downgrade(state);
    gesture.connect_cancel(move |_, _| {
        if let Some(state) = weak.upgrade() {
            state.borrow_mut().pointer(Contact::Cancel, 0., 0.);
            schedule(&state);
        }
    });
    let weak = Rc::downgrade(state);
    gesture.connect_drag_end(move |g, dx, dy| {
        let Some(state) = weak.upgrade() else { return };
        let (x, y) = g.start_point().unwrap_or_default();
        let phase = if g.current_event().is_some_and(|e| {
            matches!(
                e.event_type(),
                gdk::EventType::ButtonRelease | gdk::EventType::TouchEnd
            )
        }) {
            Contact::Up
        } else {
            Contact::Cancel
        };
        state.borrow_mut().pointer(phase, x + dx, y + dy);
        schedule(&state);
    });
    root.add_controller(gesture);
}

fn menu(state: &State, node: u64, button: &Button) {
    let mut board = state.borrow_mut();
    board.sync();
    let actions = board.session.available_actions(node);
    let mut options = Vec::new();
    if actions.can_move_up {
        options.push(("Move up".to_string(), Step::MoveUp));
    }
    if actions.can_move_down {
        options.push(("Move down".to_string(), Step::MoveDown));
    }
    for (target, id) in actions.target_lists {
        options.push((format!("Move to {id}"), Step::MoveToList(target)));
    }
    if options.is_empty() {
        return;
    }
    let frame = board.receipt.id;
    let root = board.root.clone();
    drop(board);
    // Assistive technology can activate a mounted grip outside the viewport.
    scroll::reveal(button.upcast_ref(), true);
    let items = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    let pop = gtk4::Popover::new();
    pop.set_child(Some(&items));
    pop.set_parent(&root);
    if let Some(rect) = button.compute_bounds(&root) {
        let p = rect.center();
        let x = (p.x() as i32).clamp(0, (root.width() - 1).max(0));
        let y = (p.y() as i32).clamp(0, (root.height() - 1).max(0));
        pop.set_pointing_to(Some(&gdk::Rectangle::new(x, y, 1, 1)));
    }
    for (label, action) in options {
        let option = Button::with_label(&label);
        let weak = Rc::downgrade(state);
        let menu = pop.downgrade();
        option.connect_clicked(move |_| {
            if let Some(p) = menu.upgrade() {
                p.popdown();
            }
            let Some(state) = weak.upgrade() else { return };
            let mut board = state.borrow_mut();
            if board.receipt.id != frame {
                return;
            }
            board.sync();
            let board = &mut *board;
            let event = board
                .session
                .step_action(node, action, board.now(), &mut board.engine);
            board.send(event);
        });
        items.append(&option);
    }
    pop.connect_closed(|p| p.unparent());
    pop.popup();
}

fn grip(state: &State, m: &Mount, node: u64) -> Button {
    let button = Button::builder().has_frame(false).build();
    // The authored grip supplies the drawing and the entire hit box.
    let css = gtk4::CssProvider::new();
    css.load_from_string("button { padding: 0; border: 0; min-width: 0; min-height: 0; }");
    #[allow(deprecated)]
    button
        .style_context()
        .add_provider(&css, gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION);
    let keys = gtk4::EventControllerKey::new();
    keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let weak = Rc::downgrade(state);
    keys.connect_key_pressed(move |_, key, _, _| {
        let Some(board) = weak.upgrade() else {
            return glib::Propagation::Proceed;
        };
        let result = board.borrow_mut().key(node, key);
        schedule(&board);
        result
    });
    button.add_controller(keys);
    let weak = Rc::downgrade(state);
    button.connect_clicked(move |button| {
        if let Some(state) = weak.upgrade() {
            menu(&state, node, button);
        }
    });
    if let Some(group) = m.widget.downcast_ref::<Fixed>() {
        group.put(&button, 0., 0.);
    }
    button
}

pub(super) fn install(root: &Overlay, tx: Sender<Action>) -> Update {
    let layer = Fixed::new();
    layer.set_can_target(false);
    layer.set_accessible_role(gtk4::AccessibleRole::Presentation);
    root.add_overlay(&layer);
    let copy = gtk4::Picture::new();
    copy.set_visible(false);
    layer.put(&copy, 0., 0.);
    let state = Rc::new(RefCell::new(Board {
        layer,
        copy,
        last: 0.,
        ticking: false,
        dirty: false,
        root: root.clone(),
        tx,
        receipt: Receipt::default(),
        mounts: HashMap::new(),
        buttons: HashMap::new(),
        session: ReorderSession::new(),
        engine: Engine::new(),
        origin: std::time::Instant::now(),
    }));
    pointer_input(root, &state);
    let keys = gtk4::EventControllerKey::new();
    keys.set_propagation_phase(gtk4::PropagationPhase::Capture);
    let weak = Rc::downgrade(&state);
    // Tab puts a row that the keys lifted back.
    keys.connect_key_pressed(move |_, key, _, mods| {
        let tab = matches!(key, gdk::Key::Tab | gdk::Key::ISO_Left_Tab)
            && !mods.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK);
        if let Some(state) = weak.upgrade().filter(|_| tab) {
            let mut held = state.borrow_mut();
            let board = &mut *held;
            if board.session.phase() == Phase::KeyActive {
                board.session.key_cancel(board.now(), &mut board.engine);
            }
            drop(held);
            schedule(&state);
        }
        glib::Propagation::Proceed
    });
    root.add_controller(keys);
    Box::new(move |mounts, receipt| {
        let mut board = state.borrow_mut();
        if board.receipt.deliveries != receipt.deliveries {
            let board = &mut *board;
            if board.session.phase() == Phase::KeyActive {
                board.session.key_cancel(board.now(), &mut board.engine);
            } else {
                board.pointer(Contact::Cancel, 0., 0.);
            }
        }
        board.receipt = receipt;
        board.dirty = true;
        let mut buttons = std::mem::take(&mut board.buttons);
        board.mounts.clear();
        for m in mounts {
            let node = u64::from(m.target.node);
            if let Part::Handle { disabled, .. } = m.part {
                let button = buttons
                    .remove(&node)
                    .filter(|b| b.parent().as_ref() == Some(&m.widget))
                    .unwrap_or_else(|| grip(&state, &m, node));
                button.set_size_request(m.rect.w, m.rect.h);
                button.set_sensitive(!disabled);
                button.update_property(&[Property::Label(&m.name)]);
                board.buttons.insert(node, button);
            }
            board.mounts.insert(node, m);
        }
    })
}

#[cfg(all(test, feature = "commands"))]
mod tests {
    use super::*;
    use gtk4::prelude::GtkWindowExt;
    use layers::tests::{in_app, labelled, Hand};

    const FORM: &str = r##"component App:
  state rows = ["One", "Two"]
  state name = "seed"
  state size = "m"
  state level = 3.0
  state checked = false
  state on = false
  state moves = 0
  state moved = "Nothing"
  action move(item: string, before: option<string>):
    let next = moves + 1
    moves = next
    moved = `${item} ${next}`
  view:
    column gap=4:
      button "Before"
      input value=name aria-label="Name" width=200 height=32
      textarea value=name aria-label="Notes" width=200 height=40
      select bind=size aria-label="Size":
        option "Small" value="s"
        option "Medium" value="m"
      input type="range" min=0 max=10 step=1 bind=level aria-label="Level" width=200
      input type="checkbox" checked=checked aria-label="Check"
      input type="checkbox" switch checked=on aria-label="Switch"
      input type="date" value="2028-02-01" aria-label="Day"
      input type="color" value="#ff0000" aria-label="Tint"
      button "Off" disabled=true
      input type="range" min=0 max=10 step=1 value=1 disabled=true aria-label="Still" width=200
      column tabindex=0 width=200 height=24:
        text "Box"
      row role="toolbar" aria-label="Format":
        button "Bold"
        button "Italic"
        button "Unread" aria-hidden=true
      scroll height=60 width=200:
        text "Words" height=100
        button "Within"
      scroll height=60 width=200:
        text "Only words" height=100
      button "After"
      text moved
//LIST
      list id="rows" virtualized=true reorderdrop=move height=100 estimated-item-height=44:
        for name in rows key=name:
          row height=44:
            box reorderFor="rows" width=44 height=44 touch-action="none" aria-label="Move":
              text name
"##;

    /// The columns stand side by side, and each comes whole.
    const BOARD: &str = r#"component App:
  state rows = ["One"]
  action move(item: string, before: option<string>):
    rows = rows
  view:
    column gap=4:
      button "Before"
      row gap=8:
        column width=140:
          button "Add Left"
          column tabindex=0 visibility="hidden" width=100 height=10:
            text "Document"
          list id="left" virtualized=true reorderGroup="sides" reorderdrop=move height=60 estimated-item-height=44:
            for name in rows key=name:
              row height=44:
                box reorderFor="left" width=44 height=44 touch-action="none" aria-label="Move":
                  text "Grip"
                button "Open Left" width=80
        column width=140:
          button "Add Right"
          list id="right" virtualized=true reorderGroup="sides" reorderdrop=move height=60 estimated-item-height=44:
            for name in rows key=name:
              row height=44:
                box reorderFor="right" width=44 height=44 touch-action="none" aria-label="Move":
                  text "Grip"
                button "Open Right" width=80
      button "After"
"#;

    /// Each link is a stop, and so is a button that only screen readers pass over.
    const PASSED: &str = r#"component App:
  state rows = ["One"]
  action move(item: string, before: option<string>):
    rows = rows
  view:
    column gap=4:
      button "Before"
      text "[One](https://example.com/1) and [two](https://example.com/2)" markup="markdown"
      column tabindex=0 width=200:
        button "First"
        button "Second" aria-hidden=true
        button "Third"
        button "Fourth"
      scroll height=80 width=200:
        button "Top"
        button "Middle" aria-hidden=true
        button "Lower"
        button "Bottom"
      list id="rows" virtualized=true reorderdrop=move height=60 estimated-item-height=44:
        for name in rows key=name:
          row height=44:
            box reorderFor="rows" width=44 height=44 touch-action="none" aria-label="Move":
              text name
"#;

    const CONTROLS: [&str; 14] = [
        "Before",
        "seed",
        "ExactDesktopTextArea",
        "GtkToggleButton",
        "GtkScale",
        "GtkCheckButton",
        "GtkSwitch",
        "2028-02-01",
        "GtkButton",
        "Box",
        "Bold",
        "Within",
        "GtkScrolledWindow",
        "After",
    ];

    /// The words on a button, in a box, under a grip or in a field, or else the type of the widget.
    fn focus(window: &Window) -> String {
        let Some(focus) = GtkWindowExt::focus(window) else {
            return "nothing".into();
        };
        fn words(widget: &Widget) -> Option<String> {
            let label = widget.downcast_ref::<Label>().map(|l| l.text());
            let field = widget.downcast_ref::<gtk4::Text>().map(|t| t.text());
            let own = label.or(field).map(String::from);
            own.or_else(|| {
                std::iter::successors(widget.first_child(), Widget::next_sibling)
                    .find_map(|child| words(&child))
            })
        }
        let kind = focus.type_().name().to_string();
        if ["GtkToggleButton", "GtkScrolledWindow"].contains(&kind.as_str()) {
            return kind;
        }
        let under = || focus.parent()?.first_child()?.downcast::<Label>().ok();
        let under = || under().map(|label| label.text().into());
        words(&focus).or_else(under).unwrap_or(kind)
    }

    async fn press(hand: &Hand, key: &str, to: &str) {
        hand.key(key).await;
        for _ in 0..250 {
            if focus(&hand.0) == to {
                return;
            }
            glib::timeout_future(std::time::Duration::from_millis(20)).await;
        }
        panic!("{key} moved the focus to {}, not to {to}", focus(&hand.0));
    }

    /// Go once around the window each way.
    async fn around(stops: &[&str]) -> Hand {
        let hand = Hand::opened("Before").await;
        hand.click("1", "Before").await;
        hand.focused("Before").await;
        for to in stops[1..].iter().chain(&stops[..1]) {
            press(&hand, "Tab", to).await;
        }
        for to in stops.iter().rev() {
            press(&hand, "shift+Tab", to).await;
        }
        hand
    }

    fn shown(name: &str, source: &str, hand: impl std::future::Future<Output = ()> + 'static) {
        let plan = contract::compile(source).unwrap();
        in_app(name, plan, hand, |app, plan| {
            start::show::<true, ()>(app, plan, LaunchUrl::default(), false, |_| Ok(()))
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn tab_visits_every_control_without_a_reorder_list_on_gtk() {
        let name = "reorder::tests::tab_visits_every_control_without_a_reorder_list_on_gtk";
        let page = FORM.split("//LIST").next().unwrap();
        shown(name, page, async {
            around(&CONTROLS).await.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn tab_visits_every_control_beside_a_reorder_list_on_gtk() {
        let name = "reorder::tests::tab_visits_every_control_beside_a_reorder_list_on_gtk";
        shown(name, FORM, async {
            let hand = around(&[&CONTROLS[..], &["One", "Two"]].concat()).await;
            // How far the second row is below the first.
            let apart = |window: &Window| {
                let top = |name| {
                    let row = labelled(window.upcast_ref(), name).unwrap();
                    row.compute_bounds(window).unwrap().y()
                };
                top("Two") - top("One")
            };
            for name in ["Two", "One"] {
                press(&hand, "shift+Tab", name).await;
            }
            // The rows move into view with the next layout.
            let in_view = |window: &Window| {
                let grip = GtkWindowExt::focus(window).and_then(|w| w.compute_bounds(window));
                grip.is_some_and(|r| r.y() >= 0. && r.y() + r.height() <= window.height() as f32)
            };
            hand.eventually(in_view).await;
            let rest = apart(&hand.0);
            // The row below makes room. Tab puts the lifted row back, and Space drops it.
            hand.key("space").await;
            hand.key("Down").await;
            hand.eventually(|window| apart(window) < rest - 20.).await;
            press(&hand, "Tab", "Two").await;
            hand.eventually(|window| apart(window) == rest).await;
            assert!(labelled(hand.0.upcast_ref(), "Nothing").is_some());
            press(&hand, "shift+Tab", "One").await;
            hand.run(&["key", "space", "Down", "space"]).await;
            hand.shows("One 1").await;
            hand.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn tab_finishes_a_column_of_a_board_on_gtk() {
        let name = "reorder::tests::tab_finishes_a_column_of_a_board_on_gtk";
        shown(name, BOARD, async {
            let stops = [
                "Before",
                "Add Left",
                "Grip",
                "Open Left",
                "Add Right",
                "Grip",
                "Open Right",
                "After",
            ];
            around(&stops).await.0.close();
        });
    }

    #[test]
    #[ignore = "requires an isolated X11 display with xdotool"]
    fn tab_goes_on_inside_a_text_a_box_and_a_scroller_on_gtk() {
        let name = "reorder::tests::tab_goes_on_inside_a_text_a_box_and_a_scroller_on_gtk";
        shown(name, PASSED, async {
            let hand = Hand::opened("Before").await;
            hand.click("1", "Before").await;
            hand.focused("Before").await;
            for address in ["https://example.com/1", "https://example.com/2"] {
                hand.key("Tab").await;
                let link = |window: &Window| {
                    let label = GtkWindowExt::focus(window).and_downcast::<Label>();
                    label.and_then(|label| label.current_uri())
                };
                hand.eventually(|window| link(window).as_deref() == Some(address))
                    .await;
            }
            for [first, hidden, last] in [["First", "Second", "Third"], ["Top", "Middle", "Lower"]]
            {
                hand.click("1", first).await;
                hand.focused(first).await;
                press(&hand, "Tab", hidden).await;
                press(&hand, "Tab", last).await;
                press(&hand, "shift+Tab", hidden).await;
            }
            hand.0.close();
        });
    }
}
