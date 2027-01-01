//! Drag a stand-in of another application's offer over the painted page (LLP 1263.003).
#![cfg(feature = "standard")]
mod support;
use exact_windows::{
    drops::{names, promised, Data, Drops, Names, Offer, Opened, Promised},
    files::Files,
    Display, Input, Targets,
};
use exact_windows_app::Standard;
use std::{
    io::Read,
    path::{Path, PathBuf},
    sync::{mpsc, Arc},
    time::Duration,
};
use support::*;

const PAGE: &str = r#"component Import:
  state log = ""
  state paths = ""
  action enter(e: DragEvent):
    log = log + " enter " + e.types.join("+")
  action over(e: DragEvent):
    log = log + " over"
  action leave:
    log = log + " leave"
  action around:
    log = log + " around"
  action away:
    log = log + " away"
  action pictures(e: DragEvent):
    log = log + " pictures " + e.files.map(f => f.name + ":" + f.type + ":" + f.size.toString()).join("+")
    paths = e.files.map(f => f.path).join("|")
  action anything(e: DragEvent):
    log = log + " anything " + e.files.map(f => f.name).join("+") + e.offsetX.toString() + "," + e.offsetY.toString()
  action words(e: DragEvent):
    log = log + " words " + e.items.map(i => i.type + "=" + i.data).join("+")
  action failed(reason: string):
    log = log + " " + reason
  action more:
    log = log + " more"
  view:
    column width=400:
      column height=120 dragenter=around dragleave=away drop=anything dropAccept="files" testId="outer":
        row width=200 height=60 dragenter=enter dragover=over dragleave=leave drop=pictures dropAccept="image/*" error=failed testId="pictures"
      row height=40 drop=words dropAccept="text/uri-list, text/plain" testId="words"
      row height=40 drop=words dropAccept="text/plain" testId="plain"
      row height=40 drop=words dropAccept="text/plain, text/uri-list, TEXT/PLAIN" testId="twice"
      scroll height=80 testId="scroller":
        row height=200
        row height=60 drop=anything dropAccept=".csv" testId="deep"
      text log testId="log"
      text paths testId="paths"
"#;

/// The window thread of a page, and the application that drags over it.
struct Stand {
    page: Display<Standard>,
    drops: Drops,
    files: Files,
    offer: Arc<Offer>,
    wake: mpsc::Sender<()>,
    woken: mpsc::Receiver<()>,
}

impl Stand {
    fn new(source: &str) -> Self {
        let (wake, woken) = mpsc::channel();
        Self {
            page: open(source),
            drops: Drops::default(),
            files: Files::default(),
            offer: Offer::new(Names::None, false, false),
            wake,
            woken,
        }
    }

    fn targets(&self) -> Targets {
        self.page.targets()
    }

    /// A turn of the engine as the window runs it. Returns what the window has to say.
    fn turn(&mut self) -> Option<String> {
        send(&mut self.page, Input::Tick);
        let wake = self.wake.clone();
        let ended = move || wake.send(()).unwrap();
        let why = (self.page)
            .follow_drag(&mut self.drops, &mut self.files, &ended)
            .unwrap();
        show(&mut self.page);
        why
    }

    fn carry(&mut self, files: Names, text: bool, link: bool) {
        self.offer = Offer::new(files, text, link);
    }

    fn carry_files(&mut self, paths: &[PathBuf]) {
        let files = names(paths.to_vec(), |_| None);
        self.carry(files, false, false);
    }

    /// Hold the drag over a client pixel, and ask what Windows would hear there.
    fn hold(&mut self, at: (i32, i32)) -> Option<&'static str> {
        self.targets().drag_over(&self.offer, at);
        self.turn();
        self.targets().takes_drop(&self.offer)
    }

    fn let_go(
        &self,
        at: (i32, i32),
        files: Option<Opened>,
        text: Option<&str>,
        link: Option<&str>,
    ) {
        let data = Data {
            files,
            text: text.map(str::to_owned),
            link: link.map(str::to_owned),
        };
        self.targets().dropped(&self.offer, at, data);
    }

    /// Release the files at a client pixel, and wait for their copy.
    fn release(&mut self, at: (i32, i32)) -> Option<String> {
        assert_eq!(self.hold(at), Some("Files"));
        self.release_held(at)
    }

    /// As [`Self::release`], before the engine has seen the pointer there.
    fn release_held(&mut self, at: (i32, i32)) -> Option<String> {
        let (tx, opened) = mpsc::channel();
        tx.send(self.offer.open()).unwrap();
        self.let_go(at, Some(opened), None, None);
        assert_eq!(self.turn(), None, "the copy has not ended");
        self.woken.recv_timeout(Duration::from_secs(20)).unwrap();
        self.turn()
    }

    fn release_text(&mut self, at: (i32, i32), text: Option<&str>, link: Option<&str>) {
        self.let_go(at, None, text, link);
        self.turn();
    }

    /// What the page wrote since the last call.
    fn log(&mut self, seen: &mut usize) -> String {
        let all = text(&self.page, "log");
        all[std::mem::replace(seen, all.len())..].trim().to_owned()
    }
}

fn text(page: &Display<Standard>, name: &str) -> String {
    let node = page.host.find(name).unwrap();
    page.host.snapshot().name(node).unwrap_or_default()
}

fn place(page: &Display<Standard>, name: &str) -> (i32, i32) {
    let [x, y, w, h] = bounds(page, name);
    (x + w / 2, y + h / 2)
}

fn files(folder: &Path, all: &[&str]) -> Vec<PathBuf> {
    let write = |name: &&str| {
        let path = folder.join(name);
        std::fs::write(&path, *name).unwrap();
        path
    };
    all.iter().map(write).collect()
}

#[test]
fn two_files_drop_only_where_every_kind_is_taken() {
    let folder = tempfile::tempdir().unwrap();
    let mut stand = Stand::new(PAGE);
    let mut seen = 0;
    let at = place(&stand.page, "pictures");

    // One of the two is refused here. The nearest target decides, and not the one around it.
    stand.carry_files(&files(folder.path(), &["one.png", "notes.txt"]));
    assert_eq!(stand.hold(at), None);
    let (_, opened) = mpsc::channel();
    stand.let_go(at, Some(opened), None, None);
    stand.turn();
    assert_eq!(stand.log(&mut seen), "");

    stand.carry_files(&files(folder.path(), &["one.png", "TWO.JPG"]));
    assert_eq!(stand.hold(at), Some("Files"));
    assert_eq!(stand.log(&mut seen), "around enter Files over");
    assert_eq!(stand.hold(at), Some("Files"));
    assert_eq!(stand.log(&mut seen), "", "a drag that rests is silent");
    assert_eq!(stand.release(at), None);
    assert_eq!(
        stand.log(&mut seen),
        "away pictures one.png:image/png:7+TWO.JPG:image/jpeg:7"
    );
    // The app gets handles, and never the folder that the files came from.
    let paths = text(&stand.page, "paths");
    assert_eq!(paths.split('|').count(), 2);
    for path in paths.split('|') {
        assert!(path.starts_with("app:/tmp/picked/"), "{path}");
    }
}

#[test]
fn a_drag_that_leaves_ends_its_preview() {
    let folder = tempfile::tempdir().unwrap();
    let mut stand = Stand::new(PAGE);
    let mut seen = 0;
    stand.carry_files(&files(folder.path(), &["one.png"]));
    let inner = place(&stand.page, "pictures");
    stand.hold(inner);
    stand.log(&mut seen);
    let [x, y, w, h] = bounds(&stand.page, "outer");
    assert_eq!(stand.hold((x + w - 4, y + h - 4)), Some("Files"));
    assert_eq!(stand.log(&mut seen), "leave");
    stand.targets().drag_left();
    assert_eq!(stand.targets().takes_drop(&stand.offer), None);
    stand.turn();
    assert_eq!(stand.log(&mut seen), "away");
}

#[test]
fn text_and_links_arrive_as_items() {
    let mut stand = Stand::new(PAGE);
    let mut seen = 0;
    let (words, plain) = (place(&stand.page, "words"), place(&stand.page, "plain"));
    stand.carry(Names::None, true, false);
    assert_eq!(stand.hold(place(&stand.page, "pictures")), None);
    assert_eq!(stand.hold(plain), Some("text/plain"));
    stand.release_text(plain, Some("two\nlines"), None);
    assert_eq!(stand.log(&mut seen), "words text/plain=two\nlines");

    let link = "https://example.com/?a=1,2";
    stand.carry(Names::None, true, true);
    assert_eq!(stand.hold(words), Some("text/uri-list,text/plain"));
    stand.release_text(words, Some("Example"), Some(link));
    let both = format!("words text/uri-list={link}+text/plain=Example");
    assert_eq!(stand.log(&mut seen), both);

    // The list gives the order, and a type that it names twice arrives once.
    let twice = place(&stand.page, "twice");
    stand.hold(twice);
    stand.release_text(twice, Some("Example"), Some(link));
    let both = format!("words text/plain=Example+text/uri-list={link}");
    assert_eq!(stand.log(&mut seen), both);

    // What could be read arrives without the rest.
    stand.hold(words);
    stand.release_text(words, None, Some(link));
    assert_eq!(stand.log(&mut seen), format!("words text/uri-list={link}"));

    stand.carry(Names::None, false, true);
    assert_eq!(stand.hold(plain), None);
}

#[test]
fn a_drop_reaches_the_target_where_the_scroll_shows_it() {
    let folder = tempfile::tempdir().unwrap();
    let mut stand = Stand::new(PAGE);
    let mut seen = 0;
    let [x, y, _, h] = bounds(&stand.page, "scroller");
    let at = (x + 30, y + h - 20);
    stand.carry_files(&files(folder.path(), &["table.csv"]));
    assert_eq!(stand.hold(at), None, "the target is out of view");
    send(&mut stand.page, Input::Wheel(at.0, at.1, 1000.));
    // The content moves under a drag that rests.
    stand.turn();
    assert_eq!(stand.targets().takes_drop(&stand.offer), Some("Files"));
    assert_eq!(stand.release(at), None);
    assert_eq!(stand.log(&mut seen), "anything table.csv30,40");
}

#[test]
fn a_file_over_the_limit_is_refused_by_name() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("film.png");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len((512 << 20) + 1).unwrap();
    let all = [files(folder.path(), &["one.png"]), vec![path]].concat();
    let mut stand = Stand::new(PAGE);
    let mut seen = 0;
    stand.carry_files(&all);
    // The app hears it from the target that has `error`.
    let at = place(&stand.page, "pictures");
    assert_eq!(stand.release(at), None);
    let heard = stand.log(&mut seen);
    assert!(heard.ends_with("copy-failed"), "{heard}");
    // Without a listener the window says it, and the next drop works.
    let [x, y, w, h] = bounds(&stand.page, "outer");
    let at = (x + w - 4, y + h - 4);
    let why = stand.release(at).unwrap();
    assert!(
        why.contains("“film.png”") && why.contains("512 MiB"),
        "{why}"
    );
    stand.carry_files(&all[..1]);
    assert_eq!(stand.release(at), None);
    assert!(stand.log(&mut seen).contains("anything one.png"));
}

#[test]
fn only_files_that_the_picker_would_return_have_names() {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path();
    let all = files(root, &["a.txt", "b.LNK"]);
    let named = |paths: &[PathBuf]| match names(paths.to_vec(), |_| Some(all[0].clone())) {
        Names::Files(files) => files.into_iter().map(|(_, name)| name).collect(),
        _ => Vec::new(),
    };
    // A shortcut gives the file that it points to.
    assert_eq!(named(&all), ["a.txt", "a.txt"]);
    let second = files(root, &["second.lnk"]).pop().unwrap();
    let chain = names(vec![second], |path| {
        Some(if path == all[1] {
            all[0].clone()
        } else {
            all[1].clone()
        })
    });
    assert_eq!(chain, Names::Files(vec![(all[0].clone(), "a.txt".into())]));
    assert_eq!(names(vec![all[1].clone()], |p| Some(p.into())), Names::None);
    let broken = names(vec![all[1].clone()], |_| None);
    assert_eq!(broken, Names::None);
    let to_folder = names(vec![all[1].clone()], |_| Some(root.into()));
    assert_eq!(to_folder, Names::None);
    assert!(named(&[all[0].clone(), root.into()]).is_empty(), "a folder");
    assert!(named(&[root.join("gone.txt")]).is_empty());
    assert_eq!(named(&vec![all[0].clone(); 64]).len(), 64);
    assert!(named(&vec![all[0].clone(); 65]).is_empty(), "too many");
    #[cfg(unix)]
    {
        let link = root.join("link.txt");
        std::os::unix::fs::symlink(&all[0], &link).unwrap();
        assert!(named(&[link]).is_empty(), "a link of the file system");
        let link = root.join("link.lnk");
        std::os::unix::fs::symlink(&all[1], &link).unwrap();
        assert!(named(&[link]).is_empty(), "a link to a shortcut");
    }
}

#[test]
fn no_target_takes_files_whose_names_are_not_read_yet() {
    let folder = tempfile::tempdir().unwrap();
    let mut stand = Stand::new(PAGE);
    let at = place(&stand.page, "pictures");
    stand.carry(Names::Reading, false, false);
    assert_eq!(stand.hold(at), None);
    let read = names(files(folder.path(), &["one.png"]), |_| None);
    assert!(stand.targets().drag_named(&stand.offer, read));
    stand.turn();
    assert_eq!(stand.targets().takes_drop(&stand.offer), Some("Files"));
}

#[test]
fn rows_that_stay_in_view_take_a_drag_after_a_scroll() {
    // Without a bar, a scroll paints only the rows that come into view.
    for bar in ["auto", "none"] {
        let source = format!(
            r#"component App:
  state got = ""
  action receive(e: DragEvent):
    got = e.items.map(i => i.data).join("+")
  view:
    scroll height=400 scrollbar-width="{bar}":
      row height=200
      row height=100 drop=receive dropAccept="text/plain" testId="target"
      row height=2000
"#
        );
        let mut stand = Stand::new(&source);
        stand.carry(Names::None, true, false);
        let (x, y) = place(&stand.page, "target");
        assert_eq!(stand.hold((x, y)), Some("text/plain"), "at rest, bar {bar}");
        send(&mut stand.page, Input::Wheel(x, y, 120.));
        stand.turn();
        assert_eq!(stand.hold((x, y)), None, "the page scrolled, bar {bar}");
        assert_eq!(stand.hold((x, y - 120)), Some("text/plain"), "bar {bar}");
    }
}

#[test]
fn a_release_gives_the_target_there_what_it_takes() {
    let folder = tempfile::tempdir().unwrap();
    let mut stand = Stand::new(PAGE);
    let mut seen = 0;
    let at = |name| place(&stand.page, name);
    let (words, plain, pictures) = (at("words"), at("plain"), at("pictures"));
    let link = "https://example.com/";
    // The engine last saw the drag on another target.
    stand.carry(Names::None, true, true);
    assert_eq!(stand.hold(plain), Some("text/plain"));
    stand.release_text(words, Some("Example"), Some(link));
    let both = format!("words text/uri-list={link}+text/plain=Example");
    assert_eq!(stand.log(&mut seen), both);

    let photo = names(files(folder.path(), &["one.png"]), |_| None);
    stand.carry(photo, true, true);
    assert_eq!(stand.hold(plain), Some("text/plain"));
    assert_eq!(stand.release_held(pictures), None);
    let heard = stand.log(&mut seen);
    assert!(heard.ends_with("pictures one.png:image/png:7"), "{heard}");

    assert_eq!(stand.hold(pictures), Some("Files"));
    stand.log(&mut seen);
    stand.release_text(plain, Some("Example"), Some(link));
    assert_eq!(stand.log(&mut seen), "leave away words text/plain=Example");
}

#[test]
fn files_that_match_come_without_the_text_beside_them() {
    const BOTH: &str = r#"component App:
  state got = ""
  action receive(e: DragEvent):
    got = e.types.join("+") + " " + e.files.map(f => f.name).join("+") + e.items.map(i => i.data).join("+")
  view:
    column:
      row height=100 drop=receive dropAccept="text/plain, image/*" testId="target"
      text got testId="log"
"#;
    let folder = tempfile::tempdir().unwrap();
    let mut stand = Stand::new(BOTH);
    let at = place(&stand.page, "target");
    let paths = files(folder.path(), &["one.png", "notes.txt"]);
    stand.carry(names(paths[..1].to_vec(), |_| None), true, false);
    assert_eq!(stand.release(at), None);
    assert_eq!(text(&stand.page, "log"), "Files one.png");
    stand.carry(names(paths, |_| None), true, false);
    assert_eq!(stand.hold(at), Some("text/plain"));
    stand.release_text(at, Some("Example"), None);
    assert_eq!(text(&stand.page, "log"), "text/plain Example");
}

#[test]
fn no_target_takes_a_drag_while_files_are_copied() {
    let folder = tempfile::tempdir().unwrap();
    let mut stand = Stand::new(PAGE);
    let mut seen = 0;
    let (pictures, plain) = (place(&stand.page, "pictures"), place(&stand.page, "plain"));
    stand.carry_files(&files(folder.path(), &["one.png"]));
    stand.hold(pictures);
    // The worker waits for the files, as for a slow drive.
    let (tx, opened) = mpsc::channel();
    let first = stand.offer.clone();
    stand.let_go(pictures, Some(opened), None, None);
    stand.turn();
    stand.log(&mut seen);
    stand.carry(Names::None, true, false);
    assert_eq!(stand.hold(plain), None);
    assert_eq!(stand.log(&mut seen), "", "the target keeps its preview");
    tx.send(first.open()).unwrap();
    stand.woken.recv_timeout(Duration::from_secs(20)).unwrap();
    stand.turn();
    assert_eq!(stand.log(&mut seen), "pictures one.png:image/png:7");
    assert_eq!(stand.hold(plain), Some("text/plain"));
}

#[test]
fn a_drop_uses_the_visible_part_and_the_local_coordinates_of_a_box() {
    let source = r#"component App:
  state log = ""
  action receive(e: DragEvent):
    log = e.offsetX.toString() + "," + e.offsetY.toString()
  view:
    column width=400 height=400:
      box position="absolute" left=100 top=50 width=40 height=20 scale="2 1":
        view width=40 height=20 drop=receive dropAccept="text/plain"
      box position="absolute" left=100 top=100 width=40 height=40 rotate=45:
        view width=40 height=40 drop=receive dropAccept="text/plain"
      box position="absolute" left=100 top=200 width=40 height=40 overflow="hidden" border-radius=20:
        view width=40 height=40 drop=receive dropAccept="text/plain"
      text log testId="log" position="absolute" top=300
"#;
    let mut stand = Stand::new(source);
    stand.carry(Names::None, true, false);
    assert_eq!(stand.hold((84, 60)), Some("text/plain"));
    stand.release_text((84, 60), Some("Example"), None);
    let offset = text(&stand.page, "log");
    assert_eq!(stand.hold((120, 120)), Some("text/plain"));
    let turned = stand.hold((95, 95));
    assert_eq!(stand.hold((120, 220)), Some("text/plain"));
    let rounded = stand.hold((101, 201));
    assert_eq!((offset.as_str(), turned, rounded), ("2,10", None, None));
}

#[test]
fn a_parent_keeps_its_preview_when_a_child_also_takes_the_link() {
    let source = r#"component App:
  state log = ""
  action enter(e: DragEvent):
    log = log + " enter " + e.types.join("+")
  action over(e: DragEvent):
    log = log + " over " + e.types.join("+")
  action leave(e: DragEvent):
    log = log + " leave " + e.types.join("+")
  action receive:
    log = log + " drop"
  view:
    column:
      column height=120 drop=receive dropAccept="text/plain" dragenter=enter dragover=over dragleave=leave:
        row height=60 drop=receive dropAccept="text/uri-list, text/plain" dragenter=enter dragleave=leave
      text log testId="log"
"#;
    let mut stand = Stand::new(source);
    let mut seen = 0;
    stand.carry(Names::None, true, true);
    assert_eq!(stand.hold((30, 90)), Some("text/plain"));
    assert_eq!(stand.log(&mut seen), "enter text/plain over text/plain");
    assert_eq!(stand.hold((30, 30)), Some("text/uri-list,text/plain"));
    assert_eq!(
        stand.log(&mut seen),
        "over text/plain enter text/uri-list+text/plain"
    );
    stand.hold((30, 90));
    assert_eq!(
        stand.log(&mut seen),
        "leave text/uri-list+text/plain over text/plain"
    );
}

#[test]
fn unreadable_text_and_links_close_the_preview_and_report_the_failure_once() {
    let source = r#"component App:
  state log = ""
  action receive:
    log = log + " drop"
  action leave:
    log = log + " leave"
  action failed(reason: string):
    log = log + " " + reason
  view:
    column:
      row height=60 drop=receive dropAccept="text/plain" dragleave=leave error=failed
      row height=60 drop=receive dropAccept="text/uri-list" dragleave=leave
      text log testId="log"
"#;
    let mut stand = Stand::new(source);
    let mut seen = 0;
    for (y, kind) in [(30, "text/plain"), (90, "text/uri-list")] {
        stand.carry(Names::None, true, true);
        let at = (30, y);
        assert_eq!(stand.hold(at), Some(kind));
        // OLE returned no readable data for either advertised format.
        stand.let_go(at, None, None, None);
        let message = stand.turn();
        if y == 30 {
            assert_eq!(message, None);
            assert_eq!(stand.log(&mut seen), "leave copy-failed");
        } else {
            assert!(message.unwrap().contains("64 KiB"));
            assert_eq!(stand.log(&mut seen), "leave");
        }
        assert_eq!(stand.turn(), None);
        assert_eq!(stand.log(&mut seen), "");
    }
}

#[test]
fn a_page_without_a_drop_target_does_not_wake_for_a_drag() {
    let page = open("component App:\n  view:\n    text \"Offline\"\n");
    let offer = Offer::new(Names::None, true, false);
    assert!(!page.targets().drag_over(&offer, (10, 10)));
}

/// A `FILEDESCRIPTORW` with a name, a size and the attributes of a file.
fn described(name: &str, size: Option<u64>, attributes: u32) -> Vec<u8> {
    let mut bytes = vec![0; 592];
    let flags = 0x4 | if size.is_some() { 0x40 } else { 0 };
    let size = size.unwrap_or(0);
    let fields = [
        (0, flags),
        (36, attributes),
        (64, (size >> 32) as u32),
        (68, size as u32),
    ];
    for (at, value) in fields {
        bytes[at..at + 4].copy_from_slice(&value.to_ne_bytes());
    }
    for (at, unit) in (72..).step_by(2).zip(name.encode_utf16()) {
        bytes[at..at + 2].copy_from_slice(&unit.to_ne_bytes());
    }
    bytes
}

fn group(files: &[Vec<u8>]) -> Vec<u8> {
    let count = (files.len() as u32).to_ne_bytes();
    [&count[..], &files.concat()].concat()
}

/// What an empty window holds.
const ROOM: u64 = 512 << 20;

fn no_contents(_: usize, _: &Promised) -> std::io::Result<std::io::Empty> {
    panic!("nothing may be read")
}

#[test]
fn two_files_without_a_path_drop_as_files_with_one() {
    let bytes = [b"\x89PNG attachment".to_vec(), vec![7; 300_000]];
    let mut stand = Stand::new(PAGE);
    let mut seen = 0;
    let at = place(&stand.page, "pictures");
    // The first source keeps a folder in its name, and the second does not know the size.
    let files = [
        described(r"C:\Mail\one.png", Some(bytes[0].len() as u64), 0x80),
        described("TWO.JPG", None, 0x80),
    ];
    stand.carry(promised(&group(&files), false), false, false);
    assert!(stand.offer.has_promises());
    assert_eq!(stand.hold(at), Some("Files"));
    assert_eq!(stand.log(&mut seen), "around enter Files over");

    let mut received = stand
        .offer
        .receive(ROOM, |index, _| Ok(&bytes[index][..]))
        .unwrap();
    for ((file, _), bytes) in received.iter_mut().zip(&bytes) {
        let mut copy = Vec::new();
        std::io::Seek::rewind(file).unwrap();
        file.read_to_end(&mut copy).unwrap();
        assert!(copy == *bytes);
        std::io::Seek::rewind(file).unwrap();
    }
    let (tx, opened) = mpsc::channel();
    tx.send(Ok(received)).unwrap();
    stand.let_go(at, Some(opened), None, None);
    stand.turn();
    stand.woken.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(stand.turn(), None);
    assert_eq!(
        stand.log(&mut seen),
        "away pictures one.png:image/png:15+TWO.JPG:image/jpeg:300000"
    );
    for path in text(&stand.page, "paths").split('|') {
        assert!(path.starts_with("app:/tmp/picked/"), "{path}");
    }
}

#[test]
fn a_file_without_a_path_is_refused_by_name_when_it_is_too_large() {
    let offer = |files: &[Vec<u8>]| Offer::new(promised(&group(files), false), false, false);
    let limit = 512 << 20;
    let both = [
        described("a.png", Some(1), 0),
        described("film.png", Some(limit), 0),
    ];
    let why = offer(&both).receive(ROOM, no_contents).unwrap_err();
    assert!(
        why.contains("“film.png”") && why.contains("512 MiB"),
        "{why}"
    );
    // A source can say less than it sends.
    let small = offer(&[described("film.png", Some(1), 0)]);
    let why = small
        .receive(ROOM, |_, _| Ok(std::io::repeat(1)))
        .unwrap_err();
    assert!(
        why.contains("“film.png”") && why.contains("512 MiB"),
        "{why}"
    );
    let why = small
        .receive(ROOM, |_, _| {
            Err::<std::io::Empty, _>(std::io::Error::other("It is a storage."))
        })
        .unwrap_err();
    assert_eq!(why, "“film.png”: It is a storage.");
}

#[test]
fn a_file_without_a_path_that_no_longer_fits_the_window_is_not_copied() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("held.png");
    let file = std::fs::File::create(&path).unwrap();
    file.set_len(1 << 20).unwrap();
    let mut stand = Stand::new(PAGE);
    let at = place(&stand.page, "pictures");
    stand.carry_files(&[path]);
    assert_eq!(stand.release(at), None);

    let film = promised(&group(&[described("film.png", Some(512 << 20), 0)]), false);
    stand.carry(film, false, false);
    assert_eq!(stand.hold(at), Some("Files"));
    let room = stand.targets().receives_drop(&stand.offer).unwrap();
    let why = stand.offer.receive(room, no_contents).unwrap_err();
    assert!(
        why.contains("“film.png”") && why.contains("511 MiB"),
        "{why}"
    );
}

#[test]
fn only_files_with_a_usable_name_are_promised() {
    let named = |name: &str| match promised(&group(&[described(name, None, 0)]), false) {
        Names::Promised(files) => Some(files[0].name.clone()),
        _ => None,
    };
    assert_eq!(named("../../up/a.txt").as_deref(), Some("a.txt"));
    assert_eq!(named(".env").as_deref(), Some(".env"));
    let long = "n".repeat(255);
    assert_eq!(named(&long).as_deref(), Some(long.as_str()));
    for bad in [
        "",
        "folder\\",
        "..",
        "a.txt.",
        "a.txt ",
        "a.txt:stream",
        "NUL",
        "com1.txt",
        "lpt².csv",
        "a\tb",
        &"n".repeat(256),
        &"n".repeat(260),
    ] {
        assert_eq!(named(bad), None, "{bad:?}");
    }
    let good = described("a.txt", None, 0);
    let list = |files: &[Vec<u8>]| promised(&group(files), false);
    assert_eq!(
        list(&[good.clone(), described("aux.txt", None, 0)]),
        Names::None
    );
    assert_eq!(
        list(&[good.clone(), described("folder", None, 0x10)]),
        Names::None
    );
    assert!(matches!(list(&vec![good.clone(); 64]), Names::Promised(files) if files.len() == 64));
    assert_eq!(list(&vec![good.clone(); 65]), Names::None, "too many");
    assert_eq!(list(&[]), Names::None);
    let mut short = group(&[good.clone(), good]);
    short.truncate(short.len() - 1);
    assert_eq!(
        promised(&short, false),
        Names::None,
        "fewer files than it says"
    );
    assert_eq!(promised(&[1, 0], false), Names::None);
}

#[test]
fn a_link_from_a_browser_is_not_a_file() {
    let shortcut = group(&[described("Example.URL", Some(40), 0)]);
    assert_eq!(promised(&shortcut, true), Names::None);
    assert!(matches!(promised(&shortcut, false), Names::Promised(_)));
    let picture = group(&[described("photo.png", Some(40), 0)]);
    assert!(matches!(promised(&picture, true), Names::Promised(_)));
}

#[test]
fn a_target_of_text_does_not_fetch_the_files_beside_it() {
    let mut stand = Stand::new(PAGE);
    let mut seen = 0;
    let at = |name| place(&stand.page, name);
    let (plain, pictures) = (at("plain"), at("pictures"));
    let picture = || promised(&group(&[described("photo.png", Some(3), 0)]), true);
    let link = "https://example.com/photo.png";

    stand.carry(picture(), true, true);
    assert_eq!(stand.hold(plain), Some("text/plain"));
    assert!(stand.targets().receives_drop(&stand.offer).is_none());
    stand.release_text(plain, Some("Example"), Some(link));
    assert_eq!(stand.log(&mut seen), "words text/plain=Example");

    // The person releases on the pictures before the engine has seen the pointer there.
    stand.hold(plain);
    assert!(stand.targets().receives_drop(&stand.offer).is_none());
    stand.release_text(pictures, Some("Example"), Some(link));
    let heard = stand.log(&mut seen);
    assert!(heard.ends_with("copy-failed"), "{heard}");

    stand.carry(picture(), true, true);
    assert_eq!(stand.hold(pictures), Some("Files"));
    assert!(stand.targets().receives_drop(&stand.offer).is_some());
}

#[test]
fn a_drag_that_comes_while_files_are_received_does_not_replace_them() {
    let mut stand = Stand::new(PAGE);
    let mut seen = 0;
    let at = place(&stand.page, "pictures");
    let picture = |name| promised(&group(&[described(name, Some(3), 0)]), false);
    stand.carry(picture("one.png"), false, false);
    assert_eq!(stand.hold(at), Some("Files"));
    assert!(stand.targets().receives_drop(&stand.offer).is_some());
    stand.log(&mut seen);

    // The window thread hears of it while it waits for the first source.
    let first = stand.offer.clone();
    stand.carry(picture("two.png"), false, false);
    assert_eq!(stand.hold(at), None);
    assert!(stand.targets().receives_drop(&stand.offer).is_none());
    assert!(!stand.targets().drag_left());
    stand.turn();
    assert_eq!(stand.log(&mut seen), "", "the target keeps its preview");

    let second = std::mem::replace(&mut stand.offer, first);
    let (tx, opened) = mpsc::channel();
    tx.send(stand.offer.receive(ROOM, |_, _| Ok(&b"one"[..])))
        .unwrap();
    stand.let_go(at, Some(opened), None, None);
    stand.turn();
    stand.woken.recv_timeout(Duration::from_secs(20)).unwrap();
    assert_eq!(stand.turn(), None);
    assert_eq!(stand.log(&mut seen), "away pictures one.png:image/png:3");
    stand.offer = second;
    assert_eq!(stand.hold(at), Some("Files"));
}
