use super::*;

#[path = "caret.rs"]
mod caret;
#[cfg(feature = "commands")]
#[path = "decorated.rs"]
mod decorated;
#[path = "insets.rs"]
mod insets;
#[path = "length.rs"]
mod length;
#[cfg(feature = "commands")]
#[path = "ranges.rs"]
mod ranges;
#[cfg(feature = "commands")]
#[path = "selection.rs"]
mod selection;
#[path = "sideways.rs"]
mod sideways;

fn note() -> Host<(), impl Http> {
    let plan = contract::compile(
        r#"component Note:
  state draft = "draft"
  action edit(next: string):
    draft = next
  view:
    column:
      input value=draft input=edit testId="title" aria-label="Title"
      textarea value=draft input=edit aria-label="Body" height=80
"#,
    )
    .unwrap();
    Host::boot(plan, "/", (), (), (300, 220)).unwrap()
}

#[test]
fn seeded_composition_refresh_reads_the_current_visit_without_an_edit() {
    let host = note();
    let field = target(&host, "title");
    let frames = replies(
        host,
        [
            Action::Presented(1),
            Action::RefreshField(Target { visit: 0, ..field }),
            Action::RefreshField(field),
            Action::Presented(2),
            Action::End,
        ],
    );
    assert_eq!(frames.len(), 2);
    let frame = &frames[1];
    assert_eq!(frame.edit, 0);
    assert!(!frame.expedite);
    let title = frame.controls.iter().find(|c| c.target == field).unwrap();
    assert_eq!(title.title, "draft");
}

#[test]
fn seeded_composition_refused_edit_releases_the_serial() {
    let plan = contract::compile(
        r#"component Locked:
  view:
    input value="locked" aria-label="Title" disabled=true testId="title"
"#,
    )
    .unwrap();
    let host = Host::boot(plan, "/", (), (), (300, 220)).unwrap();
    let field = target(&host, "title");
    let frames = replies(
        host,
        [
            Action::Presented(1),
            Action::Edit(field, 1, "refused".into()),
            Action::End,
        ],
    );
    assert_eq!(frames.len(), 2);
    let frame = &frames[1];
    assert_eq!(frame.edit, 1);
    let title = frame.controls.iter().find(|c| c.target == field).unwrap();
    assert_eq!(title.title, "locked");
}

fn settle_composition() {
    let context = glib::MainContext::default();
    while context.iteration(false) {}
}

pub(super) fn wait_for_editor_frame(window: &Window) {
    let clock = window.frame_clock().unwrap();
    let frame = clock.frame_counter();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    let wake = glib::timeout_add_local_once(Duration::from_secs(5), || {});
    window.queue_draw();
    while clock.frame_counter() == frame {
        assert!(std::time::Instant::now() < deadline, "no frame after focus");
        glib::MainContext::default().iteration(true);
    }
    wake.remove();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_stationary_pointer_can_pick_the_replacement_at_unmap() {
    use gtk4::StateFlags as Flags;
    let fixed = Fixed::new();
    let window = Window::builder().child(&fixed).build();
    let overlay = gtk4::Overlay::new();
    let editors = native::Editors::default();
    for flags in [
        Flags::NORMAL,
        Flags::PRELIGHT | Flags::ACTIVE,
        Flags::PRELIGHT,
    ] {
        let old = Button::with_label("Open");
        old.set_size_request(180, 60);
        fixed.put(&old, 12., 16.);
        window.present();
        wait_for_editor_frame(&window);
        old.unset_state_flags(Flags::PRELIGHT | Flags::ACTIVE);
        old.set_state_flags(flags, false);

        let field = gtk4::TextView::new();
        field.set_size_request(180, 60);
        fixed.put(&field, 12., 16.);
        let picked = Rc::new(Cell::new(None));
        let at_unmap = picked.clone();
        let parent = fixed.clone();
        let editor = field.clone();
        old.connect_unmap(move |_| {
            let target = parent.pick(30., 40., gtk4::PickFlags::DEFAULT);
            at_unmap.set(Some(target.as_ref() == Some(editor.upcast_ref())));
        });
        native::restack(
            semantics::siblings(&fixed, vec![field.clone().upcast()]),
            [old.upcast_ref()],
            &overlay,
            &editors,
        );
        assert!(old.parent().is_none());
        assert_eq!(picked.get(), Some(flags == Flags::PRELIGHT), "{flags:?}");
        fixed.remove(&field);
    }
    window.close();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_composition_protects_the_native_editor_across_app_writes() {
    let host = note();
    let mut frames = replies(host, [Action::End]);
    let mut fields = 0;
    for c in frames[0]
        .controls
        .iter_mut()
        .filter(|c| c.kind == Kind::Field)
    {
        fields += 1;
        let (tx, rx) = mpsc::channel();
        let mut native = Native::bind(
            c,
            tx,
            Rc::new(Cell::new(0)),
            &Default::default(),
            None,
            #[cfg(feature = "providers")]
            &views::Registry::default(),
        )
        .unwrap();
        let mut sources = Default::default();
        native.apply(c, 0, &mut sources);
        let editor = if c.multiline {
            native::editor(&native.widget).unwrap().upcast::<Widget>()
        } else {
            native.widget.first_child().unwrap()
        };
        let value = || {
            if let Some(text) = editor.downcast_ref::<gtk4::Text>() {
                text.text()
            } else {
                let buffer = editor.downcast_ref::<gtk4::TextView>().unwrap().buffer();
                let (a, b) = buffer.bounds();
                buffer.text(&a, &b, true)
            }
        };
        let editors = native::Editors::default();
        editors.register(&native);
        let window = Window::new();
        window.set_child(Some(&native.widget));
        gtk4::prelude::GtkWindowExt::set_focus(&window, Some(&editor));
        assert_eq!(value(), "draft");
        editor.emit_by_name::<()>("preedit-changed", &[&"日"]);
        assert!(editors.composing(&window));
        for update in ["one", "two"] {
            c.title = update.into();
            native.apply(c, 0, &mut sources);
            assert_eq!(value(), "draft");
        }
        assert!(rx.try_recv().is_err());
        editor.emit_by_name::<()>("preedit-changed", &[&""]);
        native.apply(c, 0, &mut sources);
        assert_eq!(value(), "draft");
        editor.emit_by_name::<()>("preedit-changed", &[&"月"]);
        settle_composition();
        assert!(editors.composing(&window));
        assert!(rx.try_recv().is_err());
        editor.emit_by_name::<()>("preedit-changed", &[&""]);
        settle_composition();
        assert!(!editors.composing(&window));
        assert!(matches!(rx.try_recv(), Ok(Action::RefreshField(t)) if t == c.target));
        native.apply(c, 0, &mut sources);
        assert_eq!(value(), "two");
        assert!(rx.try_recv().is_err());

        editor.emit_by_name::<()>("preedit-changed", &[&"日"]);
        c.title = "stale".into();
        native.apply(c, 0, &mut sources);
        editor.emit_by_name::<()>("preedit-changed", &[&""]);
        if let Some(text) = editor.downcast_ref::<gtk4::Text>() {
            text.insert_text("日", &mut 3);
        } else {
            let buffer = editor.downcast_ref::<gtk4::TextView>().unwrap().buffer();
            buffer.insert(&mut buffer.end_iter(), "日");
        }
        settle_composition();
        assert!(
            matches!(rx.try_recv(), Ok(Action::Edit(t, 1, s)) if t == c.target && s == "two日")
        );
        assert!(rx.try_recv().is_err());
        native.apply(c, 0, &mut sources);
        assert_eq!(value(), "two日");
        c.title = "current".into();
        native.apply(c, 1, &mut sources);
        assert_eq!(value(), "current");

        let lost = Rc::new(Cell::new(false));
        let watch = lost.clone();
        if let Some(text) = editor.downcast_ref::<gtk4::Text>() {
            text.select_region(6, 1);
            text.connect_notify_local(Some("cursor-position"), move |text, _| {
                if text.selection_bounds().is_none() {
                    watch.set(true);
                }
            });
        } else {
            let buffer = editor.downcast_ref::<gtk4::TextView>().unwrap().buffer();
            buffer.select_range(&buffer.iter_at_offset(1), &buffer.iter_at_offset(6));
            buffer.connect_has_selection_notify(move |b| {
                if !b.has_selection() {
                    watch.set(true);
                }
            });
        }
        c.title = "a日🍏".into();
        native.apply(c, 1, &mut sources);
        assert!(
            !lost.get(),
            "clearing the primary selection can lose it on X11"
        );
        assert_eq!(value(), "a日🍏");
        if let Some(text) = editor.downcast_ref::<gtk4::Text>() {
            assert_eq!(text.selection_bounds(), Some((1, 3)));
            assert_eq!(text.position(), 1);
        } else {
            let buffer = editor.downcast_ref::<gtk4::TextView>().unwrap().buffer();
            assert_eq!(buffer.cursor_position(), 1);
            assert_eq!(buffer.iter_at_mark(&buffer.selection_bound()).offset(), 3);
        }

        editor.emit_by_name::<()>("preedit-changed", &[&"木"]);
        c.title = "retired".into();
        native.apply(c, 1, &mut sources);
        editor.emit_by_name::<()>("preedit-changed", &[&""]);
        drop(native);
        settle_composition();
        assert!(rx.try_recv().is_err());
        if !c.multiline {
            let entry = window.child().and_downcast::<gtk4::Entry>().unwrap();
            entry.emit_by_name::<()>("activate", &[]);
            assert!(rx.try_recv().is_err());
        }
        window.close();
    }
    assert_eq!(fields, 2);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_composition_close_keeps_the_editor_until_surface_unmap() {
    for drain_on_close in [false, true] {
        let released = Rc::new(Cell::new(false));
        let observed = released.clone();
        glib::idle_add_local_once(move || {
            for widget in Window::list_toplevels() {
                let Some(window) = widget.downcast_ref::<Window>() else {
                    continue;
                };
                if window.title().as_deref() != Some("Close editor") {
                    continue;
                }
                let entry = Entry::new();
                window.set_child(Some(&entry));
                entry.grab_focus();
                if let Some(surface) = window.surface() {
                    let ready = surface.is_mapped()
                        && entry.is_realized()
                        && gtk4::prelude::GtkWindowExt::focus(window).is_some();
                    surface.connect_mapped_notify(move |s| {
                        if !s.is_mapped() && entry.is_realized() {
                            observed
                                .set(ready && entry.root().is_some_and(|r| r.focus().is_none()));
                        }
                    });
                }
                window.close();
                break;
            }
        });
        let options = Options {
            drain_on_close,
            ..Default::default()
        };
        window("Close editor".into(), options, |_, channels| {
            while let Ok(action) = channels.events.recv_timeout(Duration::from_secs(5)) {
                if matches!(action, Action::End) {
                    return Ok(());
                }
            }
            Err("missing window close".into())
        })
        .unwrap();
        assert!(released.get(), "drain_on_close={drain_on_close}");
    }
}

fn mounted_field(c: &Control, tx: mpsc::Sender<Action>) -> (Native, Widget) {
    mount_in_window(c, tx, Rc::default(), &Default::default())
}

fn mount_in_window(
    c: &Control,
    tx: mpsc::Sender<Action>,
    serial: Rc<Cell<u64>>,
    mounts: &native::Mounts,
) -> (Native, Widget) {
    let mut native = Native::bind(
        c,
        tx,
        serial,
        mounts,
        None,
        #[cfg(feature = "providers")]
        &views::Registry::default(),
    )
    .unwrap();
    native.apply(c, 0, &mut Default::default());
    let editor = if c.multiline {
        native::editor(&native.widget).unwrap().upcast::<Widget>()
    } else {
        native.widget.first_child().unwrap()
    };
    (native, editor)
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_textarea_replacement_sends_one_edit() {
    let mut frames = replies(note(), [Action::End]);
    let c = frames[0].controls.iter_mut().find(|c| c.multiline).unwrap();
    let (tx, rx) = mpsc::channel();
    let (_native, editor) = mounted_field(c, tx);
    let b = editor.downcast::<gtk4::TextView>().unwrap().buffer();
    let expect = |serial, value: &str| {
        assert!(matches!(rx.try_recv(), Ok(Action::Edit(t, n, s))
            if t == c.target && n == serial && s == value));
        assert!(rx.try_recv().is_err());
    };

    // GTK deletes the selection and inserts the paste in one user action.
    b.select_range(&b.iter_at_offset(1), &b.iter_at_offset(4));
    b.begin_user_action();
    assert!(b.delete_selection(true, true));
    assert!(rx.try_recv().is_err());
    assert!(b.insert_interactive_at_cursor("o", true));
    b.end_user_action();
    expect(1, "dot");

    b.select_range(&b.start_iter(), &b.end_iter());
    assert!(b.delete_selection(true, true));
    expect(2, "");
    b.begin_user_action();
    b.end_user_action();
    b.insert_at_cursor("next");
    expect(3, "next");
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_textarea_replacement_keeps_accessible_edits_in_order() {
    let mut frames = replies(note(), [Action::End]);
    let mut fields = frames[0]
        .controls
        .iter_mut()
        .filter(|c| c.kind == Kind::Field);
    let title = fields.next().unwrap();
    let body = fields.next().unwrap();
    let mounts = native::Mounts::default();
    let serial = Rc::new(Cell::new(0));
    let (tx, rx) = mpsc::channel();
    let (_title, entry) = mount_in_window(title, tx.clone(), serial.clone(), &mounts);
    let (mut native, area) = mount_in_window(body, tx.clone(), serial, &mounts);
    let b = area.downcast::<gtk4::TextView>().unwrap().buffer();
    let expect = |target, serial, value: &str| {
        let Ok(Action::Edit(t, n, s)) = rx.try_recv() else {
            panic!("missing edit {serial}");
        };
        assert_eq!((t, n, s.as_str()), (target, serial, value));
    };

    // Each AT-SPI SetTextContents call runs set_text in its own dispatch.
    let set = |text: &'static str| {
        let b = b.clone();
        glib::idle_add_local_once(move || b.set_text(text));
    };
    set("pear");
    set("");
    set("plum");
    settle_composition();
    expect(body.target, 1, "pear");
    expect(body.target, 2, "");
    expect(body.target, 3, "plum");
    assert!(!b.can_undo());

    // DeleteText and InsertText are independent edits.
    b.delete(&mut b.start_iter(), &mut b.end_iter());
    expect(body.target, 4, "");
    b.insert_at_cursor("tea");
    expect(body.target, 5, "tea");

    // Another field can receive input before GTK next goes idle.
    set("");
    glib::idle_add_local_once(move || {
        entry
            .downcast::<gtk4::Text>()
            .unwrap()
            .insert_text("X", &mut 0);
    });
    settle_composition();
    expect(body.target, 6, "");
    expect(title.target, 7, "Xdraft");

    body.title = "new".into();
    native.apply(body, 7, &mut Default::default());
    set("");
    settle_composition();
    expect(body.target, 8, "");

    native.apply(body, 8, &mut Default::default());
    glib::idle_add_local_once(move || {
        b.set_text("");
        mounts.finish_edit();
        tx.send(Action::End).unwrap();
    });
    settle_composition();
    expect(body.target, 9, "");
    assert!(matches!(rx.try_recv(), Ok(Action::End)));
    assert!(rx.try_recv().is_err());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_field_font_size_changes_without_an_edit() {
    let mut frames = replies(note(), [Action::End]);
    for multiline in [false, true] {
        let c = frames[0]
            .controls
            .iter_mut()
            .find(|c| c.kind == Kind::Field && c.multiline == multiline)
            .unwrap();
        let (tx, rx) = mpsc::channel();
        let (mut native, editor) = mounted_field(c, tx);
        let window = Window::builder().child(&native.widget).build();
        window.present();
        editor.grab_focus();
        let mut size = |font| {
            c.font = font;
            native.apply(c, 0, &mut Default::default());
            wait_for_editor_frame(&window);
            let font = editor.pango_context().font_description().unwrap();
            (font.is_size_absolute(), font.size())
        };
        let theme = size(None);
        for px in [18, 32] {
            // The label's size is absolute too, so a field matches the text beside it.
            let want = (true, px * gtk4::pango::SCALE);
            assert_eq!(size(Some(px as f32)), want, "multiline={multiline}");
        }
        assert_eq!(size(None), theme, "multiline={multiline}");
        let mut drawn = |family, weight| {
            let face = c.meta.paragraph.as_mut().unwrap();
            (face.family, face.weight) = (family, weight);
            c.font = Some(32.);
            native.apply(c, 0, &mut Default::default());
            wait_for_editor_frame(&window);
            let font = editor.pango_context().font_description().unwrap();
            let line = editor.create_pango_layout(Some("Wednesday"));
            let family = font.family().unwrap().to_string();
            (family, font.weight(), line.pixel_size().0)
        };
        use gtk4::pango::Weight::{Bold, Normal, Semibold};
        let (mono, regular, wide) = drawn(5, 400);
        assert_eq!((&*mono, regular), ("monospace", Normal));
        let (serif, regular, light) = drawn(3, 400);
        assert_eq!((&*serif, regular), ("serif", Normal));
        let (_, bold, heavy) = drawn(3, 700);
        assert_eq!(bold, Bold);
        assert_eq!(drawn(3, 610).1, Semibold);
        for (slant, style) in [(1, pango::Style::Italic), (0, pango::Style::Normal)] {
            c.meta.font_slant = slant;
            native.apply(c, 0, &mut Default::default());
            wait_for_editor_frame(&window);
            let font = editor.pango_context().font_description().unwrap();
            assert_eq!(font.style(), style, "multiline={multiline}");
        }
        // The faces have glyphs of different widths.
        assert!(light != wide && light != heavy, "{light} {wide} {heavy}");
        assert!(rx.try_iter().all(|a| !matches!(a, Action::Edit(..))));
        window.close();
    }
}

/// The picture of a widget without its caret.
pub(super) fn picture(window: &Window, widget: &impl IsA<Widget>) -> Vec<u8> {
    use gtk4::cairo::{Context, Format, ImageSurface};
    wait_for_editor_frame(window);
    let (w, h) = (widget.width(), widget.height());
    let frame = gtk4::Snapshot::new();
    gtk4::WidgetPaintable::new(Some(widget)).snapshot(&frame, w.into(), h.into());
    let image = ImageSurface::create(Format::ARgb32, w, h).unwrap();
    let context = Context::new(&image).unwrap();
    frame.to_node().unwrap().draw(&context);
    drop(context);
    image.take_data().unwrap().to_vec()
}

/// The system's font chooses whether two languages have two shapes, so a label says what to expect.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_field_language_changes_its_glyphs_without_an_edit() {
    use exact_schema::Language;
    let label = gtk4::Label::new(Some("骨直"));
    let shown = Window::builder().child(&label).build();
    shown.present();
    let mut native_shape = |tag: &str| {
        let attrs = gtk4::pango::AttrList::new();
        attrs.insert(gtk4::pango::AttrLanguage::new(
            &gtk4::pango::Language::from_string(tag),
        ));
        label.set_attributes(Some(&attrs));
        picture(&shown, &label)
    };
    let differ = native_shape("ja") != native_shape("zh-hans");
    shown.close();
    let mut frames = replies(note(), [Action::End]);
    for multiline in [false, true] {
        let c = frames[0]
            .controls
            .iter_mut()
            .find(|c| c.kind == Kind::Field && c.multiline == multiline)
            .unwrap();
        c.title = "骨直".into();
        let (tx, rx) = mpsc::channel();
        let (mut native, editor) = mounted_field(c, tx);
        let window = Window::builder().child(&native.widget).build();
        window.present();
        let place = |editor: &Widget| match editor.downcast_ref::<gtk4::TextView>() {
            Some(view) => view.buffer().cursor_position(),
            None => editor.downcast_ref::<gtk4::Text>().unwrap().position(),
        };
        match editor.downcast_ref::<gtk4::TextView>() {
            Some(view) => {
                view.set_cursor_visible(false);
                view.buffer().place_cursor(&view.buffer().iter_at_offset(1));
            }
            None => editor.downcast_ref::<gtk4::Text>().unwrap().set_position(1),
        }
        let mut shape = |tag: &str| {
            c.language = Language::parse(tag);
            native.apply(c, 0, &mut Default::default());
            assert_eq!(place(&editor), 1, "multiline={multiline} {tag}");
            picture(&window, &editor)
        };
        let system = shape("");
        let japanese = shape("ja");
        assert_eq!(
            shape("zh-Hans") != japanese,
            differ,
            "multiline={multiline}"
        );
        assert!(shape("ja") == japanese, "multiline={multiline}");
        assert!(shape("") == system, "multiline={multiline}");
        assert!(rx.try_iter().all(|a| !matches!(a, Action::Edit(..))));
        window.close();
    }
}

/// Typed text has the language too, and so has text that Markdown styles again.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_text_typed_into_an_area_takes_its_language() {
    let mut frames = replies(note(), [Action::End]);
    let c = frames[0].controls.iter_mut().find(|c| c.multiline).unwrap();
    c.language = exact_schema::Language::parse("ja");
    let (mut native, widget) = mounted_field(c, mpsc::channel().0);
    let buffer = widget.downcast::<gtk4::TextView>().unwrap().buffer();
    let spoken = || {
        let tagged = |at| {
            let tags = buffer.iter_at_offset(at).tags();
            tags.iter().any(|t| t.language().as_deref() == Some("ja"))
        };
        (0..buffer.char_count()).all(tagged)
    };
    assert!(spoken());
    for at in [0, 3, buffer.char_count() + 2] {
        buffer.insert(&mut buffer.iter_at_offset(at), "骨");
        assert!(spoken(), "after an insertion at {at}");
    }
    c.language = Default::default();
    native.apply(c, 0, &mut Default::default());
    assert!(buffer.start_iter().tags().is_empty());
}

/// The fonts of a language follow the font of the area.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_an_area_with_a_language_changes_its_font() {
    let mut frames = replies(note(), [Action::End]);
    let c = frames[0].controls.iter_mut().find(|c| c.multiline).unwrap();
    c.title = "Wednesday".into();
    let (mut native, widget) = mounted_field(c, mpsc::channel().0);
    let window = Window::builder().child(&native.widget).build();
    window.present();
    let view = widget.downcast::<gtk4::TextView>().unwrap();
    view.set_cursor_visible(false);
    let mut drawn = |family, language| {
        c.meta.paragraph.as_mut().unwrap().family = family;
        c.language = exact_schema::Language::parse(language);
        native.apply(c, 0, &mut Default::default());
        picture(&window, &view)
    };
    let plain = [5, 3].map(|family| drawn(family, ""));
    assert!(plain[0] != plain[1]);
    drawn(5, "ja");
    assert!(drawn(3, "ja") == plain[1]);
    window.close();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_composition_submit_follows_the_current_hint() {
    let mut frames = replies(note(), [Action::End]);
    let field = frames[0]
        .controls
        .iter_mut()
        .find(|c| c.kind == Kind::Field && !c.multiline)
        .unwrap();
    let (tx, rx) = mpsc::channel();
    let (mut native, editor) = mounted_field(field, tx);
    let entry = native.widget.downcast_ref::<gtk4::Entry>().unwrap().clone();
    let next = Button::new();
    let column = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    column.append(&entry);
    column.append(&next);
    let window = Window::new();
    window.set_child(Some(&column));
    window.present();
    for advance in [false, true, false] {
        field.meta.preferences = advance.then(|| {
            Box::new(exact_core_engine::FieldPreferences {
                enter_key: Some("next".into()),
                ..Default::default()
            })
        });
        field.title.push('a');
        native.apply(field, 0, &mut Default::default());
        gtk4::prelude::GtkWindowExt::set_focus(&window, Some(&editor));
        entry.emit_by_name::<()>("activate", &[]);
        assert!(matches!(rx.try_recv(), Ok(Action::Submit(t, _)) if t == field.target));
        assert!(rx.try_recv().is_err());
        let focus = gtk4::prelude::GtkWindowExt::focus(&window).unwrap();
        assert_eq!(
            focus,
            if advance {
                next.clone().upcast()
            } else {
                editor.clone()
            }
        );
    }
    window.close();
}

#[cfg(feature = "commands")]
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_collection_markdown_projects_only_acknowledged_source() {
    let mut frames = replies(note(), [Action::End]);
    let c = frames[0].controls.iter_mut().find(|c| c.multiline).unwrap();
    let source = "# 🌻 Cafe\u{301}\n**שלום**";
    c.title = source.into();
    let (tx, rx) = mpsc::channel();
    let (mut native, editor) = mounted_field(c, tx);
    let view = editor.downcast::<gtk4::TextView>().unwrap();
    let buffer = view.buffer();
    let value = || buffer.text(&buffer.start_iter(), &buffer.end_iter(), true);
    let mut sources = Default::default();
    view.emit_by_name::<()>("preedit-changed", &[&"月"]);
    c.meta.markup_markdown = true;
    native.apply(c, 0, &mut sources);
    view.emit_by_name::<()>("preedit-changed", &[&""]);
    buffer.insert(&mut buffer.end_iter(), "月");
    settle_composition();
    let edited = format!("{source}月");
    assert!(matches!(rx.try_recv(), Ok(Action::Edit(t, 1, s)) if t == c.target && s == edited));
    assert!(rx.try_recv().is_err());
    native.apply(c, 0, &mut sources);
    assert_eq!(value(), edited);
    c.title = edited.clone();
    native.apply(c, 1, &mut sources);
    settle_composition();
    assert_eq!(value(), edited);
    assert!(buffer.can_undo());
    buffer.undo();
    assert!(matches!(rx.try_recv(), Ok(Action::Edit(t, 2, s)) if t == c.target && s == source));
    c.title = source.into();
    c.meta
        .preferences
        .get_or_insert_with(Default::default)
        .read_only = true;
    native.apply(c, 2, &mut sources);
    assert!(!view.is_editable());
    let preview = exact_markdown::spoken(&exact_markdown::pieces(source));
    assert_ne!(preview, source);
    assert_eq!(value(), preview);
    assert_eq!(buffer.char_count() as usize, value().chars().count());
    assert!(!buffer.can_undo());
    c.meta.preferences.as_mut().unwrap().read_only = false;
    native.apply(c, 2, &mut sources);
    assert_eq!(value(), source);
    assert!(!buffer.can_undo());
    assert!(rx.try_recv().is_err());
}

#[cfg(feature = "commands")]
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_text_commands_follow_the_live_selection_once() {
    use native::aim::{bind, mount, run};
    for field in ["input", "textarea", r#"textarea markup="markdown""#] {
        let source = format!(
            r#"component Note:
  state draft = "a😀b"
  action update(next: string):
    draft = next
  action apply:
    focus("note")
    setSelectionRange("note", 1, 3, "backward")
    focus("note")
    setRangeText("note", "é")
    setRangeText("note", "x")
    setRangeText("note", "x", 1, 2, "select")
    setRangeText("missing", "no")
  view:
    column:
      button "Apply" testId="apply" press=apply
      {field} id="note" aria-label="Note" value=draft input=update height=80
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut host: Host =
            Host::boot_product(plan, "/", (), (), (320, 240), api::desktop_links()).unwrap();
        host.take_native_aim();
        let press = target(&host, "apply");
        let frames = replies(
            host,
            [
                Action::Presented(1),
                Action::Press(press),
                Action::Presented(2),
                Action::Press(press),
                Action::Presented(3),
                Action::End,
            ],
        );
        let mut commands = frames.into_iter().filter(|f| !f.aim.is_empty());
        let mut first = commands.next().expect("command-only frame");
        let mut second = commands.next().expect("repeated action");
        assert!(commands.next().is_none());
        assert_eq!(first.aim.len(), 6);
        let c = first
            .controls
            .iter()
            .find(|c| c.kind == Kind::Field)
            .unwrap();
        let (tx, rx) = mpsc::channel();
        let serial = Rc::new(Cell::new(0));
        let mut native = Native::bind(
            c,
            tx.clone(),
            serial.clone(),
            &Default::default(),
            None,
            #[cfg(feature = "providers")]
            &views::Registry::default(),
        )
        .unwrap();
        native.apply(c, 0, &mut Default::default());
        let window = Window::new();
        window.set_child(Some(&native.widget));
        let editors = native::Editors::watch(&window, tx.clone());
        editors.register(&native);
        window.present();
        semantics::wait_for_focus(&window);
        let body = native::editor(&native.widget);
        let line = native
            .widget
            .downcast_ref::<Entry>()
            .and_then(|e| e.delegate())
            .and_downcast::<gtk4::Text>();
        let selection = || {
            if let Some(line) = &line {
                (line.selection_bound(), line.position())
            } else {
                let b = body.as_ref().unwrap().buffer();
                (
                    b.iter_at_mark(&b.selection_bound()).offset(),
                    b.cursor_position(),
                )
            }
        };
        let field_target = c.target;
        let widgets = HashMap::from([(c.target, native)]);
        let requests = |frame: &mut Frame| {
            mount(
                &widgets,
                &editors,
                bind(std::mem::take(&mut frame.aim), &frame.controls, false, &tx),
                frame.edit,
                &tx,
            )
        };
        use crate::host::Aimed;
        use exact_core_engine::EditorCommand;
        let select = || Aimed::Edit(EditorCommand::Select);
        let requested = || vec![(field_target.node, select())];
        assert!(bind(requested(), &first.controls, true, &tx).is_empty());
        for stale in [
            Target {
                visit: field_target.visit + 1,
                ..field_target
            },
            Target {
                generation: field_target.generation + 1,
                ..field_target
            },
        ] {
            assert!(mount(&widgets, &editors, vec![(stale, select())], 0, &tx).is_empty());
        }
        let mut batch = requests(&mut first);
        let overdue = requests(&mut second);
        let rest = batch.split_off(3);
        run(batch);
        assert_eq!(selection(), (2, 1), "{field}");
        assert_eq!(serial.get(), 0);
        let editor: Widget = match &line {
            Some(text) => text.clone().upcast(),
            None => body.as_ref().unwrap().clone().upcast(),
        };
        let rejected = |command| {
            run(mount(
                &widgets,
                &editors,
                vec![(field_target, Aimed::Edit(command))],
                0,
                &tx,
            ));
            assert_eq!(selection(), (2, 1));
            assert_eq!(serial.get(), 0);
        };
        rejected(EditorCommand::Range {
            offsets: [2, 3],
            backward: false,
            ticket: 0,
        });
        editor.emit_by_name::<()>("preedit-changed", &[&"木"]);
        rejected(EditorCommand::Select);
        editor.emit_by_name::<()>("preedit-changed", &[&""]);
        rejected(EditorCommand::Select);
        settle_composition();
        run(rest);
        wait_for_editor_frame(&window);
        assert_eq!(selection(), (1, 2));
        assert_eq!(serial.get(), 2);
        assert!(editor.is_focus(), "after command batch on {field}");
        run(overdue);
        assert!(editor.is_focus(), "after repeated focus on {field}");
        assert_eq!(selection(), (1, 2));
        let edits = || {
            rx.try_iter()
                .filter_map(|a| match a {
                    Action::Edit(t, n, value) => {
                        assert_eq!(t, field_target);
                        Some((n, value))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(edits(), [(1, "aéb".into()), (2, "axb".into())]);

        use gtk4::gdk::{Key, ModifierType as M};
        let history = |key: Key, mods: M, expected: &str| {
            let keys = editor
                .observe_controllers()
                .iter::<glib::Object>()
                .flatten()
                .filter_map(|c| c.downcast::<gtk4::EventControllerKey>().ok())
                .find(|k| {
                    k.propagation_phase() == gtk4::PropagationPhase::Capture
                        && k.im_context().is_none()
                })
                .expect("history controller");
            keys.emit_by_name::<bool>("key-pressed", &[&key, &0u32, &(mods | M::CONTROL_MASK)]);
            wait_for_editor_frame(&window);
            if let Some(text) = &line {
                assert_eq!(text.text(), expected);
            } else {
                let b = body.as_ref().unwrap().buffer();
                let (a, z) = b.bounds();
                assert_eq!(b.text(&a, &z, true), expected);
            }
        };
        let undo = |expected| history(Key::z, M::empty(), expected);
        undo("aéb");
        undo("a😀b");
        if line.is_some() {
            let (a, z) = selection();
            assert_eq!((a.min(z), a.max(z)), (1, 2));
        }
        assert_eq!(edits(), [(3, "aéb".into()), (4, "a😀b".into())]);
        history(Key::z, M::SHIFT_MASK, "aéb");
        history(Key::y, M::empty(), "axb");
        assert_eq!(edits(), [(5, "aéb".into()), (6, "axb".into())]);

        let mut widgets = widgets;
        let native = widgets.get_mut(&field_target).unwrap();
        let mut control = first
            .controls
            .into_iter()
            .find(|c| c.kind == Kind::Field)
            .unwrap();
        control.title = "axb".into();
        native.apply(&control, serial.get(), &mut Default::default());
        undo("aéb");
        assert_eq!(edits(), [(7, "aéb".into())]);
        if let Some(text) = &line {
            text.select_region(2, 1);
        }
        control.title = "fresh".into();
        native.apply(&control, serial.get(), &mut Default::default());
        undo("fresh");
        history(Key::y, M::empty(), "fresh");
        if let Some(text) = &line {
            use exact_core_engine::{ReplacementSelection, TextReplacement};
            let replace = |value: &str, range| {
                let command = EditorCommand::Replace(Box::new(TextReplacement {
                    text: value.into(),
                    range: Some(range),
                    selection: ReplacementSelection::End,
                }));
                run(mount(
                    &widgets,
                    &editors,
                    vec![(field_target, Aimed::Edit(command))],
                    serial.get(),
                    &tx,
                ));
            };
            text.set_max_length(6);
            text.set_overwrite_mode(true);
            replace("xy", [1, 1]);
            assert_eq!(text.text(), "fresh");
            assert!(edits().is_empty());
            replace("é", [1, 1]);
            assert!(text.is_overwrite_mode());
            assert_eq!(text.text(), "féresh");
            replace("", [3, 5]);
            assert_eq!(text.text(), "férh");
            assert_eq!(edits(), [(8, "féresh".into()), (9, "férh".into())]);
            undo("féresh");
            undo("fresh");
            assert_eq!(edits(), [(10, "féresh".into()), (11, "fresh".into())]);
            text.set_visibility(false);
            replace("a", [2, 3]);
            assert_eq!(edits(), [(12, "frash".into())]);
            text.set_visibility(true);
            undo("frash");
        }
        assert!(edits().is_empty());
        window.close();
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_textarea_hint_stays_out_of_the_document() {
    use gtk4::cairo::{Context, Format, ImageSurface};
    let plan = contract::compile(
        r##"component Draft:
  state note = ""
  action edit(next: string):
    note = next
  view:
    column:
      textarea value=note input=edit aria-label="Body" placeholder="Start here" height=88:
        ::placeholder:
          color="#ff0000"
"##,
    )
    .unwrap();
    let host: Host = Host::boot(plan, "/", (), (), (260, 160)).unwrap();
    let mut frames = replies(host, [Action::End]);
    let c = frames[0].controls.iter_mut().find(|c| c.multiline).unwrap();
    let (tx, rx) = mpsc::channel();
    let (mut native, widget) = mounted_field(c, tx);
    let view = widget.downcast::<gtk4::TextView>().unwrap();
    let buffer = view.buffer();
    let window = Window::builder().child(&native.widget).build();
    window.present();
    view.grab_focus();
    let inked = || {
        wait_for_editor_frame(&window);
        let (w, h) = (view.width(), view.height());
        let frame = gtk4::Snapshot::new();
        gtk4::WidgetPaintable::new(Some(&view)).snapshot(&frame, w.into(), h.into());
        let image = ImageSurface::create(Format::ARgb32, w, h).unwrap();
        frame
            .to_node()
            .unwrap()
            .draw(&Context::new(&image).unwrap());
        let mut ink = [false; 2];
        let (mut min, mut max) = ([i32::MAX; 2], [i32::MIN; 2]);
        image
            .with_data(|pixels| {
                for (i, pixel) in pixels.chunks_exact(4).enumerate() {
                    let [_, r, g, b] = u32::from_ne_bytes(pixel.try_into().unwrap()).to_be_bytes();
                    let red = r > 165 && g < 100 && b < 100;
                    let green = g > 165 && r < 100 && b < 100;
                    ink[0] |= red;
                    ink[1] |= green;
                    if red || green {
                        let at = [i as i32 % w, i as i32 / w];
                        min = std::array::from_fn(|k| min[k].min(at[k]));
                        max = std::array::from_fn(|k| max[k].max(at[k]));
                    }
                }
            })
            .unwrap();
        (ink, min, max)
    };
    let hint = || inked().0;
    let accessible =
        || gtk4::test_accessible_has_property(&view, gtk4::AccessibleProperty::Placeholder);
    assert_eq!(
        hint(),
        [true, false],
        "show the hint on a focused empty field"
    );
    assert!(accessible());
    assert_eq!(buffer.char_count(), 0);
    assert!(!buffer.can_undo());
    let extent = || {
        (
            view.width(),
            view.height(),
            view.vadjustment().unwrap().upper(),
        )
    };
    let empty = extent();
    view.emit_by_name::<()>("preedit-changed", &[&"字"]);
    assert_eq!(hint(), [false, false]);
    view.emit_by_name::<()>("preedit-changed", &[&""]);
    settle_composition();
    assert_eq!(hint(), [true, false]);
    let prefs = c.meta.preferences.as_mut().unwrap();
    prefs.placeholder_colour = Some([0xff0000ff, 0x00ff00ff]);
    prefs.read_only = true;
    c.palette.dark = true;
    native.apply(c, 0, &mut Default::default());
    assert!(!view.is_editable());
    assert_eq!(hint(), [false, true], "the same hint follows the palette");
    c.meta.preferences.as_mut().unwrap().read_only = false;
    c.meta.placeholder = Some("n ".repeat(400));
    native.apply(c, 0, &mut Default::default());
    let (ink, start, end) = inked();
    assert_eq!(ink, [false, true]);
    assert_eq!(extent(), empty);
    let (w, h) = (view.width(), view.height());
    assert!(
        end[0] >= w - 24 && end[1] >= h - 30,
        "the hint fills {end:?}"
    );
    // The right and the bottom inset change alone: each has to repaint the hint.
    for [top, right, bottom, left] in [[6, 24, 0, 8], [6, 24, 30, 8], [12, 24, 30, 36]] {
        c.inner = Some(Box::new(crate::desktop::worker::Inner {
            clip: None,
            text: [top, right, bottom, left].map(|v| v as f32),
            ..Default::default()
        }));
        native.apply(c, 0, &mut Default::default());
        let (ink, min, max) = inked();
        assert_eq!(ink, [false, true]);
        // The default margins are 8 on the left and 6 above.
        assert_eq!(
            min,
            [start[0] + left - 8, start[1] + top - 6],
            "the hint starts at the insets"
        );
        assert!(
            max[0] < w - right && max[1] < h - bottom,
            "the hint ends at {max:?}"
        );
    }
    c.inner = None;
    native.apply(c, 0, &mut Default::default());
    assert_eq!(inked(), ([false, true], start, end));
    assert!(rx.try_iter().all(|a| !matches!(a, Action::Edit(..))));
    buffer.begin_user_action();
    buffer.insert_at_cursor("draft");
    buffer.end_user_action();
    native.apply(c, 0, &mut Default::default());
    assert_eq!(
        hint(),
        [false, false],
        "use live text before the acknowledgment"
    );
    assert!(accessible());
    buffer.undo();
    assert_eq!(hint(), [false, true]);
    c.meta.placeholder = None;
    native.apply(c, 2, &mut Default::default());
    assert_eq!(hint(), [false, false]);
    assert!(!accessible());
    assert_eq!(extent(), empty);
    assert!(buffer.can_redo());
    let edits: Vec<_> = rx
        .try_iter()
        .filter_map(|a| match a {
            Action::Edit(_, _, text) => Some(text),
            _ => None,
        })
        .collect();
    assert_eq!(edits, ["draft", ""]);
    window.close();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_held_row_keeps_wheel_travel_when_focus_leaves() {
    let host = note();
    let (tx, _) = mpsc::channel();
    let list = scroll::Scroll::new(target(&host, "title"), tx);
    let window = Window::builder()
        .child(&list.window)
        .default_width(320)
        .default_height(180)
        .build();
    list.apply(&Port {
        extent: (320, 1600),
        hide_bars: true,
        leftward: false,
        joins_press: true,
        pictured: false,
        across: false,
        quiet: None,
        program: None,
        rows: Some(Box::new(scroll::MountedRows {
            bounds: (0, 1200),
            shift: 0.,
        })),
        end: Default::default(),
        snap: Default::default(),
    });
    let axis = list.window.vadjustment();
    let first = Button::with_label("First mounted");
    list.content.put(&first, 0., 320.);
    window.present();
    wait_for_editor_frame(&window);
    for pressed in [false, true] {
        for child_first in [true, false] {
            let row = Fixed::new();
            let held = Button::with_label("Leaving");
            row.put(&held, 0., 0.);
            list.content.put(&row, 0., 48.);
            axis.set_value(0.);
            wait_for_editor_frame(&window);
            window.set_focus_visible(false);
            assert!(held.grab_focus());
            if pressed {
                held.set_state_flags(gtk4::StateFlags::ACTIVE, false);
            } else {
                held.unset_state_flags(gtk4::StateFlags::ACTIVE | gtk4::StateFlags::PRELIGHT);
            }
            axis.set_value(640.);
            let mut retiring: [&Widget; 2] = [held.upcast_ref(), row.upcast_ref()];
            if !child_first {
                retiring.reverse();
            }
            native::restack(
                semantics::siblings(&list.content, vec![first.clone().upcast()]),
                retiring,
                &gtk4::Overlay::new(),
                &Default::default(),
            );
            wait_for_editor_frame(&window);
            wait_for_editor_frame(&window);
            assert!(
                list.window.is_focus(),
                "focus moved to an overscan row, pressed {pressed}, child first {child_first}"
            );
            assert_eq!(axis.value(), 640.);
            assert!(held.parent().is_none() && row.parent().is_none());
        }
    }
    window.close();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_stationary_pointer_survives_a_retiring_row_in_either_order() {
    use gtk4::StateFlags as Flags;
    let list = Fixed::new();
    let window = Window::builder().child(&list).build();
    let overlay = gtk4::Overlay::new();
    let editors = native::Editors::default();
    for child_first in [true, false] {
        for pressed in [false, true] {
            let row = Fixed::new();
            let old = Button::with_label("Open");
            old.set_size_request(180, 60);
            row.put(&old, 0., 0.);
            list.put(&row, 12., 16.);
            window.present();
            wait_for_editor_frame(&window);
            row.unset_state_flags(Flags::PRELIGHT | Flags::ACTIVE);
            old.unset_state_flags(Flags::PRELIGHT | Flags::ACTIVE);
            old.set_state_flags(Flags::PRELIGHT, false);
            if pressed {
                row.set_state_flags(Flags::PRELIGHT, false);
                old.set_state_flags(Flags::ACTIVE, false);
            }

            let new = Button::with_label("Details");
            new.set_size_request(180, 60);
            list.put(&new, 12., 16.);
            let picked = Rc::new(Cell::new(None));
            let result = picked.clone();
            let parent = list.clone();
            let expected = new.clone();
            old.connect_unmap(move |_| {
                let hit = parent.pick(30., 40., gtk4::PickFlags::DEFAULT);
                result.set(Some(
                    hit.is_some_and(|w| w == expected || w.is_ancestor(&expected)),
                ));
            });

            let mut retiring: [&Widget; 2] = [old.upcast_ref(), row.upcast_ref()];
            if !child_first {
                retiring.reverse();
            }
            native::restack(
                semantics::siblings(&list, vec![new.clone().upcast()]),
                retiring,
                &overlay,
                &editors,
            );
            assert_eq!(
                picked.get(),
                Some(!pressed),
                "child first {child_first}, pressed {pressed}"
            );
            assert!(row.parent().is_none() && old.parent().is_none());
            list.remove(&new);
        }
    }
    window.close();
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_list_query_preserves_only_the_held_button() {
    let source = r##"component App:
  state picked = -1
  action choose(n: number):
    picked = n
  view:
    list(virtualized=true, listStyle="none", estimated-item-height=48, width="100%", height="100%"):
      for n in range(64) key=n:
        button(display="flex", press=choose(n), width="100%", height=48, flex-shrink=0, appearance="none", background-color=(picked == n ? "#008356" : "#222332")):
          text(`Entry ${n}`, color="#ffffff", font-size=16)
"##;
    let plan = contract::compile(source).unwrap();
    for replace in [false, true] {
        let host: Host = Host::boot(plan.clone(), "/", (), (), (320, 192)).unwrap();
        let frame = replies(host, [Action::Presented(1), Action::End])
            .pop()
            .unwrap();
        let mut controls = frame.controls.into_iter();
        let port = controls.next().unwrap();
        let (tx, rx) = mpsc::channel();
        let list = scroll::Scroll::new(port.target, tx.clone());
        list.apply(port.port.as_ref().unwrap());
        let window = Window::builder()
            .child(&list.window)
            .default_width(320)
            .default_height(192)
            .build();
        let rows = controls.as_slice();
        let target = rows[3].target;
        let count = rows.len();
        let (x, y) = (50., f64::from(rows[2].rect.y) + 12.);
        let edge = f64::from(rows[4].rect.y);
        // One hover listener anywhere in the batch requires native controls.
        let last = count - 1;
        controls.as_mut_slice()[last].meta.has_hover = true;
        list.project_rows(
            port.target,
            &mut controls,
            &tx,
            true,
            None,
            &mut HashMap::new(),
        );
        assert_eq!(controls.len(), count);
        controls.as_mut_slice()[last].meta.has_hover = false;
        list.project_rows(
            port.target,
            &mut controls,
            &tx,
            true,
            None,
            &mut HashMap::new(),
        );
        assert_eq!(controls.len(), 0);
        // The surrounding window already owns focus before a list appears.
        list.window.set_focusable(true);
        gtk4::prelude::GtkWindowExt::set_focus(&window, Some(&list.window));
        window.present();
        wait_for_editor_frame(&window);
        let layer = &list.content;
        assert!(layer.first_child().is_none());
        let gesture = layer
            .observe_controllers()
            .iter::<glib::Object>()
            .flatten()
            .find_map(|o| o.downcast::<gtk4::GestureClick>().ok())
            .unwrap();
        // The first pixel of the next row is outside the pressed button.
        gesture.emit_by_name::<()>("pressed", &[&1i32, &x, &y]);
        gesture.emit_by_name::<()>("released", &[&1i32, &x, &edge]);
        assert!(!rx.try_iter().any(|a| matches!(a, Action::Press(_))));
        gesture.emit_by_name::<()>("pressed", &[&1i32, &x, &y]);
        let entry = layer.first_accessible_child().unwrap();
        assert_eq!(entry.accessible_role(), gtk4::AccessibleRole::ListItem);
        let objects = list.collect_rows();
        assert_eq!(objects.len(), count);
        let old = &objects[3].1.widget;
        assert_eq!(objects[3].0, target);
        let row = old.parent().unwrap().downcast::<Fixed>().unwrap();
        if replace {
            row.remove(old);
            let next = Button::new();
            next.set_size_request(320, 48);
            row.put(&next, 0., 0.);
            wait_for_editor_frame(&window);
            assert_eq!(
                layer.pick(x, y, gtk4::PickFlags::DEFAULT).as_ref(),
                Some(next.upcast_ref())
            );
        }
        gesture.emit_by_name::<()>("released", &[&1i32, &x, &y]);
        let mut actions = rx.try_iter().filter_map(|action| match action {
            Action::Press(t) => Some(t),
            _ => None,
        });
        assert_eq!(actions.next(), (!replace).then_some(target));
        assert_eq!(actions.next(), None);
        window.close();
    }
}

/// The button is a widget over the page. An opaque item that `order` puts above it needs a
/// widget of its own, because the page is under every widget.
#[test]
fn seeded_opaque_item_raised_by_order_covers_the_button_under_it() {
    for (order, covers) in [("", false), ("order=1", true), ("z-index=1", true)] {
        let plan = contract::compile(&format!(
            r##"component App:
  view:
    row:
      box testId="panel" {order} width=60 height=40 margin-right=-60 background-color="#003399"
      button "Under" testId="under" width=60 height=40
"##
        ))
        .unwrap();
        let mut host: Host = Host::boot(plan, "/", (), (), (200, 64)).unwrap();
        host.frame().unwrap();
        let (_, controls, _) = project::<false>(
            &mut Vec::new(),
            &host.surface(),
            None,
            &Visits::default(),
            false,
            &HashMap::new(),
            Pictures::default(),
            #[cfg(feature = "world-trial")]
            &mut Receipt::default(),
        )
        .unwrap();
        let at = |id| {
            let node = host.find(id).unwrap();
            controls.iter().position(|c| c.target.node == node)
        };
        let panel = at("panel").filter(|&panel| controls[panel].background.is_some());
        assert_eq!(panel > at("under"), covers, "{order}");
    }
}
