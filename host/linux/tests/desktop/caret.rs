//! The caret of a scrolled editor and the candidate window at it.
use super::*;
use crate::desktop::focus;
use crate::host::reveal::Align;

fn block_on<T>(future: impl std::future::Future<Output = T>) -> T {
    glib::MainContext::default().block_on(future)
}

fn caret_window(
    port: &gtk4::ScrolledWindow,
    editor: &impl IsA<Widget>,
    width: i32,
    height: i32,
) -> Window {
    // A tiling compositor can size the window to show the whole document.
    port.set_size_request(width, height);
    let fixed = Fixed::new();
    fixed.put(port, 0., 0.);
    let window = Window::builder().child(&fixed).build();
    window.present();
    editor.grab_focus();
    // Initial focus schedules its own reveal. Finish it before manual scrolling.
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !editor.has_focus() {
        assert!(
            std::time::Instant::now() < deadline,
            "editor did not receive focus"
        );
        wait_for_editor_frame(&window);
    }
    wait_for_editor_frame(&window);
    settle_composition();
    assert_eq!(port.vadjustment().page_size(), f64::from(height));
    window
}

/// Run `act` in the next frame, before the scrollers move in it. An idle comes only after the frame.
fn in_frame(window: &Window, act: impl FnOnce() + 'static) {
    let clock = window.frame_clock().unwrap();
    let act = Cell::new(Some(act));
    let handler = clock.connect_before_paint(move |_| {
        if let Some(act) = act.take() {
            act();
        }
    });
    wait_for_editor_frame(window);
    clock.disconnect(handler);
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_sticky_caret_reveals_the_active_line_on_input_only() {
    let frames = replies(note(), [Action::End]);
    for c in frames[0].controls.iter().filter(|c| c.kind == Kind::Field) {
        let (tx, _) = mpsc::channel();
        let (native, editor) = mounted_field(c, tx.clone());
        let scroll = scroll::Scroll::new(c.target, tx);
        scroll.apply(&Port {
            extent: (320, 3000),
            hide_bars: true,
            leftward: false,
            joins_press: true,
            pictured: false,
            across: false,
            quiet: None,
            program: None,
            rows: None,
            end: Default::default(),
            snap: Default::default(),
        });
        let heading = Button::new();
        heading.set_size_request(320, 64);
        scroll.content.put(&native.widget, 0., 220.);
        scroll.content.put(&heading, 0., 0.);
        let foot = Button::new();
        scroll.content.put(&foot, 0., 2500.);
        scroll.pin(
            heading.upcast_ref(),
            Rect {
                x: 0,
                y: 0,
                w: 320,
                h: 64,
            },
            scroll::Sticky {
                owner: c.target,
                top: 0.,
                travel: 220.,
            },
        );
        let window = caret_window(&scroll.window, &editor, 320, 160);
        let axis = scroll.window.vadjustment();
        let cover = |offset| {
            axis.set_value(offset);
            wait_for_editor_frame(&window);
            assert_eq!(axis.value(), offset);
        };
        let field = editor.clone();
        let move_cursor = move |offset| {
            if let Some(text) = field.downcast_ref::<gtk4::Text>() {
                text.set_position(offset);
            } else {
                let buffer = field.downcast_ref::<gtk4::TextView>().unwrap().buffer();
                buffer.place_cursor(&buffer.iter_at_offset(offset));
            }
        };
        let check = |step: &str| {
            // The entry frame or the first text line with its margin clears
            // the 64-pixel heading at document position 220.
            assert!(
                (155.0..=159.0).contains(&axis.value()),
                "{step} at {}",
                axis.value()
            );
        };
        cover(215.);
        editor.emit_by_name::<()>("preedit-changed", &[&"日"]);
        settle_composition();
        check("input");
        editor.emit_by_name::<()>("preedit-changed", &[&""]);
        settle_composition();

        cover(215.);
        move_cursor(2);
        settle_composition();
        check("cursor");
        cover(215.);
        move_cursor(1);
        heading.grab_focus();
        settle_composition();
        assert_eq!(axis.value(), 215.);
        editor.grab_focus();
        settle_composition();
        check("focus");
        // GTK's focus animation can restore the old offset on its next tick.
        wait_for_editor_frame(&window);
        check("focus after paint");

        // A scroll that follows the caret's move wins.
        cover(215.);
        move_cursor(2);
        axis.set_value(300.);
        settle_composition();
        assert_eq!(axis.value(), 300.);

        // Also while the field has just got the focus.
        cover(215.);
        heading.grab_focus();
        settle_composition();
        editor.grab_focus();
        move_cursor(1);
        axis.set_value(300.);
        settle_composition();
        assert_eq!(axis.value(), 300.);

        // A key brings the caret back from a scroll that is still on its way.
        let wheels = scroll.window.observe_controllers();
        let wheels = wheels.iter::<glib::Object>().flatten();
        let wheel = wheels
            .filter_map(|c| c.downcast::<gtk4::EventControllerScroll>().ok())
            .next()
            .unwrap();
        let smooth = |to: &Widget| {
            let how = Align {
                smooth: true,
                ..Align::FRAGMENT
            };
            scroll::align(to, how);
        };
        let key = |offset| {
            let move_cursor = move_cursor.clone();
            in_frame(&window, move || move_cursor(offset));
            settle_composition();
        };
        let passes = |offset| {
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            while axis.value() < offset {
                let value = axis.value();
                assert!(std::time::Instant::now() < deadline, "stays at {value}");
                wait_for_editor_frame(&window);
            }
        };
        for fling in [false, true] {
            cover(215.);
            if fling {
                wheel.emit_by_name::<()>("decelerate", &[&0f64, &2000f64]);
            } else {
                smooth(foot.upcast_ref());
            }
            passes(400.);
            key(if fling { 1 } else { 2 });
            check("key on the way");
            wait_for_editor_frame(&window);
            check("frame after the key");
        }
        // A scroll that keeps the caret in view goes on.
        heading.set_visible(false);
        cover(100.);
        smooth(native.widget.upcast_ref());
        passes(101.);
        key(2);
        passes(220.);
        heading.set_visible(true);

        // The field has the focus again when the window is active again. The view stays.
        cover(215.);
        let other = Window::builder().title("Other").build();
        other.present();
        block_on(focus::give(&other)).unwrap();
        assert!(!editor.has_focus());
        block_on(focus::give(&window)).unwrap();
        assert!(editor.has_focus());
        settle_composition();
        wait_for_editor_frame(&window);
        assert_eq!(axis.value(), 215.);

        // `focus` clears the heading before the window is active.
        block_on(focus::give(&other)).unwrap();
        heading.grab_focus();
        cover(215.);
        scroll::reveal(&native.widget, true);
        check("focus in an inactive window");
        other.close();
        block_on(focus::give(&window)).unwrap();

        heading.set_visible(false);
        cover(215.);
        move_cursor(3);
        settle_composition();
        assert_eq!(axis.value(), 215.);

        heading.set_visible(true);
        scroll.content.move_(&native.widget, 0., 320.);
        cover(315.);
        move_cursor(2);
        settle_composition();
        assert_eq!(axis.value(), 315.);
        window.close();
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_windowed_caret_tracks_the_displayed_rows_and_ignores_app_writes() {
    let mut frames = replies(note(), [Action::End]);
    let c = frames[0]
        .controls
        .iter_mut()
        .find(|c| c.kind == Kind::Field && !c.multiline)
        .unwrap();
    let (tx, _) = mpsc::channel();
    let (mut native, editor) = mounted_field(c, tx.clone());
    native.widget.set_size_request(150, 44);
    let editor = editor.downcast::<gtk4::Text>().unwrap();
    let port = |rows| Port {
        extent: (960, 1200),
        hide_bars: true,
        leftward: false,
        joins_press: true,
        pictured: false,
        across: false,
        quiet: None,
        program: None,
        rows,
        end: Default::default(),
        snap: Default::default(),
    };
    let outer = scroll::Scroll::new(c.target, tx.clone());
    outer.apply(&port(None));
    let list = scroll::Scroll::new(c.target, tx);
    list.apply(&port(Some(Box::new(scroll::MountedRows {
        bounds: (400, 800),
        shift: 0.,
    }))));
    list.window.set_size_request(240, 140);
    list.content.put(&native.widget, 420., 550.);
    outer.content.put(&list.window, 320., 300.);
    let window = caret_window(&outer.window, &editor, 300, 180);
    let layout = || {
        settle_composition();
        wait_for_editor_frame(&window);
    };
    let axis = list.window.vadjustment();
    let page = outer.window.vadjustment();
    let cover = |requested| {
        page.set_value(0.);
        outer.window.hadjustment().set_value(0.);
        list.window.hadjustment().set_value(0.);
        axis.set_value(requested);
        layout();
        assert_eq!(axis.value(), requested);
        assert_eq!(page.value(), 0.);
    };
    let check = || {
        let (caret, _) = editor.compute_cursor_extents(editor.position() as usize);
        for viewport in [&list.window, &outer.window] {
            let p = editor
                .compute_point(viewport, &graphene::Point::new(caret.x(), caret.y()))
                .unwrap();
            assert!(
                p.y() >= 0. && p.y() + caret.height() <= viewport.height() as f32,
                "caret outside viewport at {p:?}, requested {}, page {}",
                axis.value(),
                page.value()
            );
            assert!(
                p.x() >= 6. && p.x() < viewport.width() as f32 - 6.,
                "horizontal caret at {p:?}"
            );
        }
    };
    // A pending jump displays the end of the mounted rows. Moving the
    // insertion point must reveal the same row in both enclosing ports.
    cover(970.);
    editor.set_position(2);
    layout();
    check();
    assert!((549.0..=551.0).contains(&axis.value()));
    assert!((163.0..=166.0).contains(&page.value()));

    // Rows that were measured since carry the offset with the field, which GTK places in its next
    // frame. That is no scroll.
    cover(600.);
    editor.set_position(1);
    list.apply(&port(Some(Box::new(scroll::MountedRows {
        bounds: (600, 1000),
        shift: 200.,
    }))));
    list.content.move_(&native.widget, 420., 750.);
    assert_eq!(axis.value(), 800.);
    layout();
    layout();
    check();
    let first = || {
        list.apply(&port(Some(Box::new(scroll::MountedRows {
            bounds: (400, 800),
            shift: 0.,
        }))));
        list.content.move_(&native.widget, 420., 550.);
    };
    first();
    layout();

    // A scroll between the wait for that frame and the frame wins.
    cover(600.);
    editor.set_position(2);
    list.apply(&port(Some(Box::new(scroll::MountedRows {
        bounds: (600, 1000),
        shift: 200.,
    }))));
    list.content.move_(&native.widget, 420., 750.);
    let later = axis.clone();
    glib::idle_add_local_once(move || later.set_value(840.));
    layout();
    layout();
    assert_eq!(axis.value(), 840.);
    first();
    layout();

    cover(0.);
    c.title = "a".into();
    native.apply(c, 0, &mut Default::default());
    layout();
    assert_eq!(editor.text(), "a");
    assert_eq!(axis.value(), 0.);
    assert_eq!(page.value(), 0.);
    editor.emit_by_name::<()>("preedit-changed", &[&"日"]);
    layout();
    check();
    editor.emit_by_name::<()>("preedit-changed", &[&""]);

    native.widget.set_size_request(540, 44);
    cover(970.);
    assert!(editor.width() > list.window.width());
    editor.set_position(0);
    layout();
    check();

    // Focusing a wide entry can animate the viewport towards its far
    // edge while Home places the cursor in the part already on screen.
    let x = list.window.hadjustment();
    x.set_value(396.);
    layout();
    let viewport = list
        .window
        .child()
        .and_downcast::<gtk4::Viewport>()
        .unwrap();
    viewport.scroll_to(&native.widget, None);
    wait_for_editor_frame(&window);
    let typed = editor.clone();
    in_frame(&window, move || typed.set_position(1));
    layout();
    check();
    let before = x.value();
    wait_for_editor_frame(&window);
    wait_for_editor_frame(&window);
    assert_eq!(x.value(), before, "focus animation hid a visible cursor");
    check();

    // With animations disabled the offset changes before GTK lays
    // out the new position of the entry inside its parent.
    x.set_value(x.upper());
    editor.set_position(0);
    layout();
    check();
    window.close();
}

// A provider can discard duplicate cursor rectangles before it converts
// widget coordinates to surface coordinates.
#[derive(Default)]
pub struct CandidateData {
    last: Cell<Option<gdk::Rectangle>>,
    sent: Cell<u32>,
    moved: Cell<u32>,
}

#[glib::object_subclass]
impl ObjectSubclass for CandidateData {
    const NAME: &'static str = "ExactTestCandidateContext";
    type Type = CandidateContext;
    type ParentType = gtk4::IMContext;
}
impl ObjectImpl for CandidateData {}
impl IMContextImpl for CandidateData {
    fn preedit_string(&self) -> (glib::GString, gtk4::pango::AttrList, i32) {
        ("draft".into(), gtk4::pango::AttrList::new(), 0)
    }

    fn set_cursor_location(&self, area: &gdk::Rectangle) {
        self.sent.set(self.sent.get() + 1);
        if self.last.replace(Some(*area)) != Some(*area) {
            self.moved.set(self.moved.get() + 1);
        }
    }
}

glib::wrapper! {
    pub struct CandidateContext(ObjectSubclass<CandidateData>) @extends gtk4::IMContext;
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_candidate_location_follows_composing_fields_through_scroll() {
    let frames = replies(note(), [Action::End]);
    for c in frames[0].controls.iter().filter(|c| c.kind == Kind::Field) {
        let (tx, _) = mpsc::channel();
        let (native, field) = mounted_field(c, tx.clone());
        native.widget.set_size_request(240, 76);
        let scroll = scroll::Scroll::new(c.target, tx);
        scroll.apply(&Port {
            extent: (640, 720),
            hide_bars: true,
            leftward: false,
            joins_press: true,
            pictured: false,
            across: false,
            quiet: None,
            program: None,
            rows: None,
            end: Default::default(),
            snap: Default::default(),
        });
        let other = Button::new();
        scroll.content.put(&native.widget, 84., 112.);
        scroll.content.put(&other, 0., 140.);
        // A tiling compositor can make the window wider than the document.
        scroll.window.set_size_request(360, 228);
        let fixed = Fixed::new();
        fixed.put(&scroll.window, 0., 0.);
        let window = Window::builder().child(&fixed).build();
        window.present();
        field.grab_focus();
        settle_composition();
        let key = field
            .observe_controllers()
            .iter::<glib::Object>()
            .flatten()
            .filter_map(|c| c.downcast::<gtk4::EventControllerKey>().ok())
            .find(|k| k.im_context().is_some())
            .unwrap();
        let original = key.im_context().unwrap();
        let probe = glib::Object::new::<CandidateContext>();
        key.set_im_context(Some(&probe));
        let log = probe.imp();
        wait_for_editor_frame(&window);
        let place = |x, y| {
            scroll.window.hadjustment().set_value(x);
            scroll.window.vadjustment().set_value(y);
            wait_for_editor_frame(&window);
        };
        let composing = |text: &str| {
            field.emit_by_name::<()>("preedit-changed", &[&text]);
            settle_composition();
        };
        place(0., 0.);
        let initial = log.sent.get();
        place(0., 32.);
        assert_eq!(log.sent.get(), initial);
        composing("字");
        place(0., 32.);
        let first = log
            .last
            .get()
            .expect("composition needs a cursor rectangle");
        assert!(first.height() > 0);
        let sent = log.sent.get();
        place(0., 32.);
        assert_eq!(log.sent.get(), sent, "unchanged paint");
        for (x, y) in [(0., 68.), (40., 68.), (40., 92.)] {
            let before = log.moved.get();
            place(x, y);
            assert!(log.moved.get() > before, "duplicate dropped at {x} {y}");
            let current = log.last.get().unwrap();
            assert_eq!(
                (current.x(), current.y(), current.height()),
                (first.x(), first.y(), first.height())
            );
        }
        composing("");
        let sent = log.sent.get();
        place(40., 56.);
        assert_eq!(log.sent.get(), sent);
        composing("月");
        place(40., 56.);
        assert!(log.sent.get() > sent);
        other.grab_focus();
        let sent = log.sent.get();
        place(40., 85.);
        assert_eq!(log.sent.get(), sent);
        if let Some(text) = field.downcast_ref::<gtk4::Text>() {
            // The provider marks the whole word with its cursor at the start.
            native.widget.set_size_request(530, 44);
            scroll.content.move_(&native.widget, 332., 96.);
            text.grab_focus();
            text.set_position(0);
            settle_composition();
            place(0., 0.);
            composing("draft");
            wait_for_editor_frame(&window);
            let (end, _) = text.compute_cursor_extents(5);
            let point = text
                .compute_point(&scroll.window, &graphene::Point::new(end.x(), 0.))
                .unwrap();
            assert!(point.x() < 360., "clipped marked text at {point:?}");
            composing("");
        }
        key.set_im_context(Some(&original));
        window.close();
    }
}
