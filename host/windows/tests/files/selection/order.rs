use super::*;

#[test]
fn seeded_sizes_round_once_after_summing_only_a_complete_file_range() {
    let (root, mut app, _, wait) = listing(&[]);
    fs::create_dir(root.path().join("a")).unwrap();
    for (name, size) in [
        ("b", 1023),
        ("c", 1536),
        ("d", 1_048_575),
        ("e", 1470),
        ("f", 1470),
    ] {
        fs::File::create(root.path().join(name))
            .unwrap()
            .set_len(size)
            .unwrap();
    }
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    for (index, label) in ["Folder   ›", "1023 B", "1.5 KiB", "1 MiB"]
        .iter()
        .enumerate()
    {
        assert_eq!(
            app.host.text(&format!("size-{index}")).as_deref(),
            Some(*label)
        );
    }
    let shift = Held {
        shift: true,
        ..Held::default()
    };
    let label = |app: &Display<DirectoryCalls>, id: &str| {
        app.host
            .snapshot()
            .name(app.host.find(id).unwrap())
            .unwrap()
    };
    assert_eq!(label(&app, "open-0"), "a, folder");
    assert_eq!(label(&app, "open-2"), "c, 1536 bytes");
    key(&mut app, "Home", Held::default());
    assert_eq!(label(&app, "selection"), "Open folder a");
    key(&mut app, "ArrowDown", Held::default());
    assert_eq!(app.host.focus(), app.host.find("preview"));
    assert_eq!(label(&app, "preview"), "Preview b, 1023 bytes");
    assert_eq!(label(&app, "copy"), "Copy name of b");
    key(&mut app, "Enter", Held::default());
    settle(&mut app, &wait);
    assert_eq!(label(&app, "preview"), "Hide preview of b");
    key(&mut app, "Escape", Held::default());
    assert_eq!(
        app.host.text("detail").as_deref(),
        Some("b    /    1023 bytes")
    );
    key(&mut app, "ArrowDown", shift);
    assert_eq!(app.host.text("range-size").as_deref(), Some("2.5 KiB"));
    key(&mut app, "Home", shift);
    assert!(app.host.find("range-size").is_none());
    assert_eq!(
        app.host.text("range-count").as_deref(),
        Some("2 selected on this page")
    );
    key(&mut app, "End", Held::default());
    assert_eq!(label(&app, "preview"), "Preview f, 1470 bytes");
    key(&mut app, "ArrowUp", shift);
    assert_eq!(app.host.text("range-size").as_deref(), Some("2.9 KiB"));
}

#[test]
fn seeded_newest_uses_the_displayed_times_until_refresh() {
    let names = ["A.txt", "B.txt", "C.txt", "D.txt"].map(String::from);
    let (root, mut app, copied, wait) = listing(&names);
    let set_time = |index: usize, seconds| {
        File::options()
            .write(true)
            .open(root.path().join(&names[index]))
            .unwrap()
            .set_modified(std::time::UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
    };
    let midnight = 1_704_067_200;
    fs::write(root.path().join("B.txt"), "The longest file").unwrap();
    for (index, seconds) in [0, midnight, midnight + 3600, midnight + 3600]
        .into_iter()
        .enumerate()
    {
        set_time(index, seconds);
    }
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    press(&mut app, "open-1");
    press(&mut app, "preview");
    settle(&mut app, &wait);
    set_time(1, midnight + 86400);
    press(&mut app, "newest");
    assert_eq!(
        app.host.text("content").as_deref(),
        Some("The longest file")
    );
    assert_eq!(app.host.unanswered(), 0);
    assert!(app.host.text("detail").unwrap().starts_with("B.txt"));
    assert_eq!(
        app.host.text("modified-1").as_deref(),
        Some("2024-01-01 12:00 AM UTC")
    );
    assert_eq!(app.host.text("modified-0").as_deref(), Some("Date unknown"));
    let plain = Held::default();
    key(&mut app, "Escape", plain);
    key(&mut app, "Home", plain);
    key(
        &mut app,
        "ArrowDown",
        Held {
            shift: true,
            ..plain
        },
    );
    key(
        &mut app,
        "c",
        Held {
            control: true,
            ..plain
        },
    );
    assert_eq!(copied.try_recv().unwrap(), "C.txt\nD.txt");
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("B.txt"));
    assert_eq!(
        app.host.text("modified-1").as_deref(),
        Some("2024-01-02 12:00 AM UTC")
    );
    press(&mut app, "largest");
    assert!(app.host.find("modified-1").is_none());
    press(&mut app, "newest");
    press(&mut app, "newest");
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("A.txt"));
}

#[test]
fn hourly_seeded_largest_keeps_name_pages_and_copies_in_display_order() {
    let names: Vec<_> = (0..130).map(|n| format!("File {n:03}")).collect();
    let (root, mut app, receive, wait) = listing(&names);
    for (i, size) in [(127, 11), (3, 8), (5, 8), (128, 10), (129, 120)] {
        fs::write(root.path().join(&names[i]), vec![b'x'; size]).unwrap();
    }
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    press(&mut app, "largest");
    assert_eq!(app.host.unanswered(), 0);
    let plain = Held::default();
    let shift = Held {
        shift: true,
        ..plain
    };
    let ctrl = Held {
        control: true,
        ..plain
    };
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("File 127"));
    press(&mut app, "largest");
    assert!(app.host.find("open-127").is_some());
    press(&mut app, "largest");
    assert!(app.host.find("open-127").is_some());
    key(&mut app, "ArrowDown", shift);
    key(&mut app, "ArrowDown", shift);
    key(&mut app, "c", ctrl);
    assert_eq!(receive.try_recv().unwrap(), "File 127\nFile 003\nFile 005");
    let stale = app.targets().capture(Input::Stroke("c", ctrl, false));
    press(&mut app, "largest");
    assert!(app.host.find("range-count").is_none());
    press(&mut app, "largest");
    key(&mut app, "Home", plain);
    key(&mut app, "ArrowDown", shift);
    app.deliver(stale, |frame, _| Ok(frame)).unwrap();
    assert!(receive.try_recv().is_err());
    key(&mut app, "End", plain);
    assert!(app.host.text("detail").unwrap().starts_with("File 126"));
    key(&mut app, "ArrowDown", plain);
    settle(&mut app, &wait);
    assert!(app.host.text("detail").unwrap().starts_with("File 129"));
    press(&mut app, "largest");
    assert!(app.host.text("detail").unwrap().starts_with("File 129"));
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("File 128"));
}

#[test]
fn seeded_largest_keeps_the_open_copy_and_restores_each_folder_order() {
    let (root, mut app, _, wait) = listing(&["A".into(), "B".into()]);
    fs::write(root.path().join("B"), "longer").unwrap();
    let folder = root.path().join("C");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("D"), "").unwrap();
    fs::write(folder.join("E"), "child").unwrap();
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    let plain = Held::default();
    key(&mut app, "End", plain);
    key(&mut app, "ArrowUp", plain);
    press(&mut app, "preview");
    settle(&mut app, &wait);
    fs::write(root.path().join("B"), "replacement").unwrap();
    press(&mut app, "largest");
    assert_eq!(app.host.unanswered(), 0);
    assert_eq!(app.host.text("content").as_deref(), Some("longer"));
    key(&mut app, "ArrowDown", plain);
    assert!(app.host.text("detail").unwrap().starts_with("A "));
    key(&mut app, "ArrowDown", plain);
    key(&mut app, "Enter", plain);
    settle(&mut app, &wait);
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("D "));
    press(&mut app, "largest");
    press(&mut app, "back");
    settle(&mut app, &wait);
    assert!(app.host.text("detail").unwrap().starts_with("C "));
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("B "));
    press(&mut app, "forward");
    settle(&mut app, &wait);
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("E "));
    fs::remove_file(folder.join("E")).unwrap();
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    assert!(app.host.find("detail").is_none());
    key(&mut app, "Home", plain);
    assert!(app.host.text("detail").unwrap().starts_with("D "));
}

#[test]
fn seeded_largest_filters_without_io_and_requests_pictures_in_view_order() {
    let temp = tempfile::tempdir().unwrap();
    for (name, body) in [
        ("A.png", ""),
        ("B.png", ""),
        ("C.png", "large"),
        ("D", "larger"),
    ] {
        fs::write(temp.path().join(name), body).unwrap();
    }
    let mut folder = Folder::open(temp.path()).unwrap();
    let (send, receive) = mpsc::sync_channel(2);
    let calls = DirectoryCalls(send, PicturePreview::default());
    let mut app = Display::with_calls(plan().unwrap(), calls, (640, 480), 96, || {}).unwrap();
    let show = |frame, _| Ok(frame);
    app.dispatch(Input::Expose, show).unwrap();
    let (_, answer) = receive.try_recv().unwrap();
    let mut page = folder.read("", 0, "", false, false, "").unwrap();
    page.entries[0].file = false;
    let photos = [page.entries[2].id.clone(), page.entries[1].id.clone()];
    answer.give(Ok(page.value()));
    app.dispatch(Input::Tick, show).unwrap();
    press(&mut app, "largest");
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, ".PNG").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), show).unwrap();
    key(&mut app, "End", Held::default());
    assert_eq!(
        app.host.text("detail").as_deref(),
        Some("This item is unavailable.")
    );
    key(&mut app, "Home", Held::default());
    assert!(app.host.text("detail").unwrap().starts_with("C.png"));
    assert!(receive.try_recv().is_err());
    press(&mut app, "photos");
    let (request, _) = receive.try_recv().unwrap();
    let Request::Thumbnails(keys) = request else {
        panic!("expected pictures");
    };
    assert_eq!(keys, photos);
}

#[test]
fn seeded_largest_keeps_a_full_row_beside_search_and_preview_controls() {
    let (root, mut app, _, wait) = listing(&["Trip A.png".into(), "Trip B.png".into()]);
    fs::write(root.path().join("Trip A.png"), sample(80, 50)).unwrap();
    press(&mut app, "refresh");
    settle(&mut app, &wait);
    let (face, shown) = app.input_face().unwrap();
    let mut draft = exact_windows_editor::Document::new(face.field, shown, "").unwrap();
    let edit = draft.replace(0..0, "Trip").unwrap().unwrap();
    app.deliver(app.targets().edit(edit), |f, _| Ok(f)).unwrap();
    press(&mut app, "search-folder");
    settle(&mut app, &wait);
    press(&mut app, "largest");
    key(&mut app, "Home", Held::default());
    press(&mut app, "preview");
    settle(&mut app, &wait);
    assert!(app.host.find("photo").is_some());
    let list = app.host.find("entries").unwrap();
    let height = app.host.snapshot().item(list).unwrap().node.height;
    assert!(height >= 42., "only {height} pixels for files");
}
