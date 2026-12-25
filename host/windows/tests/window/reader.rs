use super::*;

#[test]
fn seeded_a_reader_compares_changes_with_the_controls_already_shown() {
    let targets = Targets::default();
    let title_bar = targets.watch_buttons();
    let mut add = Button {
        id: Id {
            session: 1,
            node: 1,
            generation: 1,
            appeared: 1,
        },
        name: "Add".into(),
        shortcuts: String::new(),
        bounds: Rect::default(),
        enabled: true,
        focused: false,
    };
    title_bar.shown.lock().unwrap().items.controls = Arc::from([add.clone()]);
    let reader = targets.watch_buttons().listen(1);
    let previous = reader.previous.borrow();
    assert!(Arc::ptr_eq(&previous.controls, &title_bar.current()));
    add.enabled = false;
    title_bar.shown.lock().unwrap().items.controls = Arc::from([add.clone()]);
    let last = previous.controls.iter().find(|b| b.id == add.id);
    assert_eq!(last.map(|b| b.enabled), Some(true));
    assert!(!title_bar.current()[0].enabled);
}

#[test]
fn seeded_a_first_reader_shares_the_empty_snapshot() {
    let watch = Targets::default().watch_buttons();
    let empty: Arc<[Button]> = Arc::from([]);
    watch.shown.lock().unwrap().items.controls = empty.clone();
    let reader = watch.listen(1);
    assert!(Arc::ptr_eq(&reader.previous.borrow().controls, &empty));
    reader.disconnect();
    let window = reader.watch.shown.lock().unwrap().window;
    assert_eq!(window, 0);
}

#[test]
fn seeded_button_notifications_end_with_the_current_reader() {
    let targets = Targets::default();
    let shortcut = targets.watch_buttons();
    let window = || shortcut.shown.lock().unwrap().window;
    let old = targets.watch_buttons().listen(1);
    drop(targets.watch_buttons());
    assert_eq!(window(), 1);
    let next = targets.watch_buttons().listen(1);
    drop(old);
    assert_eq!(window(), 1);
    drop(next);
    assert_eq!(window(), 0);
}
