#[path = "../../linux/tests/photos/large.rs"]
pub(crate) mod large;
use super::{
    detail::{Cover, Detail, Held},
    picture::{still, Codec, Decode, Decodes, File},
    web_pictures, Program,
};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

fn place(width: i32, height: i32) -> display::frame::Place {
    display::frame::Place {
        size: (width, height),
        fit: 0,
        scale: (1., 1.),
    }
}

#[test]
fn seeded_picture_alone_keeps_the_window_notifier() {
    let preview = |view| {
        let source = format!("component App:\n  view:\n    {view}\n");
        let plan = contract::compile(&source).unwrap();
        assert!(plan.fetches.is_empty());
        Program::preview(&plan.encode(), "/").unwrap()
    };
    let text = preview("text \"Offline\"");
    #[cfg(all(feature = "drops", not(feature = "system-theme")))]
    assert!(text
        .notifier(
            &(),
            super::Targets::for_program::<()>(&text).platform_events()
        )
        .is_none());
    assert!(text.notifier(&(), false).is_none());
    assert!(text.notifier(&(), true).is_some());
    let picture =
        preview(r#"image "https://feed.example/cover" aria-label="Cover" width=20 height=20"#);
    assert!(picture.notifier(&(), false).is_some());
}

#[test]
fn seeded_the_apps_own_jpeg_starts_small_and_can_become_whole() {
    let photo = large::jpeg(4000, 3000);
    let own = |cover| still(&photo, File::Saved, &Default::default(), &cover).unwrap();
    let first = own(Cover::Unknown);
    assert_eq!(first.held().unwrap().pixels, (2000, 1500));
    let boxed = |w, h| {
        let detail = Detail::told((1, 1), (1, 1));
        detail.drawn("photo", place(w, h));
        own(detail.cover("photo", false))
    };
    let whole = boxed(4000, 3000);
    assert_eq!((whole.picture.width, whole.held()), (4000, None));
    let small = boxed(300, 100);
    assert_eq!(small.held().unwrap().pixels, (300, 100));
}

#[test]
fn a_picture_that_the_page_does_not_need_yet_has_its_size_and_no_pixels() {
    let photo = large::jpeg(900, 1200);
    let later = |bytes: &[u8]| {
        let shown = still(bytes, File::Named, &Default::default(), &Cover::Later);
        shown.map(|shown| (shown.natural, shown.picture.pixels.len()))
    };
    assert_eq!(later(&photo).unwrap(), ((900., 1200.), 0));
    // A file that cannot show says so at once.
    assert!(later(&photo[..100]).is_err());
}

#[test]
fn seeded_a_picture_that_a_thread_finishes_while_the_page_asks_is_not_lost() {
    let decodes = Decodes::default();
    let done = decodes.clone();
    let (start, started) = std::sync::mpsc::channel::<String>();
    std::thread::spawn(move || {
        for name in started {
            done.set(name, Some(Err("done".into())));
        }
    });
    for turn in 0..20_000 {
        let name = turn.to_string();
        decodes.set(name.clone(), None);
        start.send(name.clone()).unwrap();
        let since = Instant::now();
        while !matches!(decodes.take(&name), Some(Some(_))) {
            assert!(since.elapsed() < Duration::from_secs(5), "{turn} is lost");
        }
        assert!(decodes.take(&name).is_none(), "{turn} is given twice");
    }
}

#[test]
fn seeded_a_picture_that_no_page_takes_is_dropped() {
    let decodes = Decodes::default();
    let (wake, woken) = mpsc::channel();
    let start = |source: &str, kept| {
        let wake = wake.clone();
        let done = move || wake.send(()).unwrap();
        decodes.start(source.into(), kept, |_| Err("done".into()), done)
    };
    let left = start("left", Duration::ZERO);
    left.join().unwrap();
    assert!(decodes.take("left").is_none(), "it is held for good");
    woken.recv().unwrap();
    start("shown", Duration::MAX);
    woken.recv().unwrap();
    assert!(matches!(decodes.take("shown"), Some(Some(Err(_)))));
}

#[test]
fn seeded_a_photo_that_only_the_page_still_holds_asks_once_for_more() {
    // Nothing listens on this port.
    let url = "http://127.0.0.1:1/photo.jpg";
    let detail = Detail::default();
    detail.drawn(url, place(800, 600));
    let natural = (1600, 1200);
    let held = Held {
        pixels: (500, 375),
        natural,
        limit: crate::detail::Limit::Pixels(natural),
    };
    detail.holds(url, Some(held));
    assert!(detail.wants(url));
    let (send, woken) = mpsc::channel();
    let wake = Arc::new(move || send.send(()).unwrap());
    let (mut ask, _web) = web_pictures::open(
        Default::default(),
        #[cfg(feature = "provider-images")]
        None,
        detail.clone(),
        None,
        Arc::downgrade(&wake),
    )
    .unwrap();
    assert!(ask(url).is_none());
    woken.recv_timeout(Duration::from_secs(20)).unwrap();
    assert!(!detail.wants(url));
}

/// The decoded pictures that the page no longer needs stay only for an address that can return.
#[test]
fn a_picture_that_its_resource_let_go_leaves_no_pixels() {
    use std::io::{BufRead, BufReader, Write};
    let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = server.local_addr().unwrap();
    std::thread::spawn(move || {
        let mut file = Vec::new();
        image::codecs::webp::WebPEncoder::new_lossless(&mut file)
            .encode(&[208; 16], 2, 2, image::ExtendedColorType::Rgba8)
            .unwrap();
        for mut peer in server.incoming().map_while(Result::ok) {
            let mut lines = BufReader::new(&peer).lines().map_while(Result::ok);
            let photo = lines.next().unwrap().contains("/b ");
            lines.take_while(|line| !line.is_empty()).for_each(drop);
            let file = if photo {
                b"\0\0\0\x10ftypheic\0\0\0\0"
            } else {
                &file[..]
            };
            let head = "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length:";
            let _ = write!(peer, "{head} {}\r\n\r\n", file.len());
            let _ = peer.write_all(file);
        }
    });
    let source = r#"source thumb(id: string) -> Image:
  url "http://ORIGIN/{id}"

component App:
  state open = true
  derive shown = open ? ["a", "b"] : []
  resource pictures = thumb(id) for id in shown
  action leave:
    open = false
  view:
    column:
      for id, i in shown key=id:
        image (pictures.at(i)?.src ?? "") aria-label=id width=20 height=20
      button "Leave" press=leave testId="leave" height=8
"#;
    let plan = contract::compile(&source.replace("ORIGIN", &origin.to_string())).unwrap();
    let http = display::reads::Reads::open().unwrap();
    let (send, woken) = mpsc::channel();
    let ready = send.clone();
    let wake = Arc::new(move || drop(ready.send(())));
    let decode: Decode = |_, _| {
        let (width, height, rgba) = (2, 2, vec![208; 16]);
        let raster = exact_linux_api::Raster {
            width,
            height,
            rgba,
        };
        Ok((raster, width, height))
    };
    let (pictures, web) = web_pictures::open(
        Codec(Arc::new(Mutex::new(decode))),
        #[cfg(feature = "provider-images")]
        None,
        Detail::default(),
        display::Http::pictures(&http).cloned(),
        Arc::downgrade(&wake),
    )
    .unwrap();
    let mut host: display::Host<(), display::reads::Reads> =
        display::Host::boot(plan, "/", (), http, (100, 80)).unwrap();
    host.wake_with(Box::new(move || drop(send.send(()))));
    host.still_pictures_with(pictures);
    let turn = |host: &mut display::Host<(), display::reads::Reads>| {
        host.settle().unwrap();
        host.frame().unwrap();
    };
    turn(&mut host);
    while web.kept() < 2 {
        woken.recv_timeout(Duration::from_secs(20)).unwrap();
        turn(&mut host);
    }
    host.press(host.find("leave").unwrap()).unwrap();
    turn(&mut host);
    assert_eq!((host.pictures_held(), web.kept()), (0, 0));
}

/// The window would answer a shared number with the first meaning. This reads the numbers written as
/// `WM_APP + n`, in the files of the window itself and not of its child controls.
#[test]
fn each_message_of_the_window_has_its_own_number() {
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut left = vec![source.join("win32.rs"), source.join("backdrop.rs")];
    let mut folders = vec![source.join("win32")];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            let list = if path.is_dir() {
                &mut folders
            } else {
                &mut left
            };
            list.push(path);
        }
    }
    let mut numbers = std::collections::BTreeMap::new();
    for path in left
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "rs"))
    {
        for line in std::fs::read_to_string(path).unwrap().lines() {
            let Some((name, number)) = line.split_once("WM_APP + ") else {
                continue;
            };
            let number = number.trim_end_matches(';');
            let number = match number.strip_prefix("0x") {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            let here = format!("{}: {}", path.display(), name.trim());
            if let Some(other) = numbers.insert(number.unwrap(), here.clone()) {
                panic!("{here} has the number of {other}");
            }
        }
    }
    assert!(numbers.len() > 20, "{numbers:?}");
}
