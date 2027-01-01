//! A Contract page shares through a double of the panel.
use super::*;
use crate::{Display, Input, Sources};
use display::host::Launch;
use std::{cell::RefCell, path::PathBuf, rc::Rc, sync::Arc};

const READ: &str = "fs.read app:/data";

const PAGE: &str = r##"type Page = { canShare: bool, canShareFiles: bool, platform: string }
component App:
  state files = ["app:/data/walk.txt", "app:/data/old/walk.txt"]
  state word = "words"
  resource page = exactPage() as shape Page
  mutation outcome as shape string
  action all:
    share(title="Trip", text="Walk", url="https://example.com/walk", files=files, html="<b>Walk</b>")
  action words:
    share(text="Walk")
  action elsewhere:
    if page.platform == "ios":
      share(text="Walk", preview="#card")
    else:
      share(text="Walk")
  action link:
    share(url="mailto:me@example.com", title="Write")
  action both:
    share(text="Write to", url="mailto:me@example.com")
  action rich:
    share(html="<b>Walk</b>", text="Walk")
  action saved:
    share(files=files)
  action missing:
    send outcome = share(text="Walk", files=["app:/data/walk.txt", "app:/data/none.txt"])
  action send:
    send outcome = share(title="Trip", text="Walk", url="https://example.com/walk", files=files, html="<b>Walk</b>")
  action relative:
    send outcome = share(url=`/${word}`)
  action local:
    send outcome = share(url=`file:${word}`)
  action picture:
    send outcome = share(files=[`#${word}`])
  view:
    column:
      text `${page.canShare} ${page.canShareFiles}` testId="can"
      text (pending(outcome) ? "open" : (failed(outcome) ? "failed" : (outcome ?? "none"))) testId="outcome"
      button "All" press=all testId="all"
      button "Words" id="card" press=words testId="words"
      button "Elsewhere" press=elsewhere testId="elsewhere"
      button "Link" press=link testId="link"
      button "Both" press=both testId="both"
      button "Rich" press=rich testId="rich"
      button "Saved" press=saved testId="saved"
      button "Missing" press=missing testId="missing"
      button "Send" press=send testId="send"
      button "Relative" press=relative testId="relative"
      button "Local" press=local testId="local"
      button "Picture" press=picture testId="picture"
"##;

struct Page(PathBuf, &'static str);

impl crate::Calls for Page {
    fn call(&mut self, source: &str, args: &[Value], answer: crate::Answer) {
        ().call(source, args, answer);
    }
}

impl Sources for Page {
    const NAMES: &'static [&'static str] = &[];
    const DATA: bool = true;
    const OUTSIDE: bool = true;
    fn preview_files(&self) -> Option<(PathBuf, String)> {
        Some((self.0.clone(), self.1.into()))
    }
}

/// What the panel reads. Each file is its name and content.
#[derive(Debug, Default, PartialEq)]
struct Seen {
    title: Option<String>,
    text: Option<String>,
    url: Option<String>,
    html: Option<String>,
    files: Vec<(String, String)>,
}

struct Window {
    page: Display<Page>,
    desk: Arc<Desk<PathBuf>>,
    seen: Rc<RefCell<Vec<(u64, Seen)>>>,
    _folder: tempfile::TempDir,
}

impl Window {
    fn open(grants: &'static str) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().join("data");
        std::fs::create_dir_all(data.join("old")).unwrap();
        std::fs::write(data.join("walk.txt"), "new").unwrap();
        std::fs::write(data.join("old/walk.txt"), "old").unwrap();
        let plan = contract::compile(PAGE).unwrap();
        let app = Page(data.clone(), grants);
        let mut page = Display::with_calls(plan, app, (300, 600), 96, || {}).unwrap();
        let desk = Arc::new(Desk::default());
        let (root, admitted) = (folder.path().join("shared"), desk.clone());
        page.host.on_launch(move |request| {
            let Launch::Share(share) = request else {
                panic!("this page only shares")
            };
            if let Some((token, files)) = admitted.begin(*share) {
                let copies = stage(&root, (&data, grants), &files, |p| Ok(p.to_owned()));
                admitted.ready(token, copies);
            }
        });
        let mut window = Self {
            page,
            desk,
            seen: Default::default(),
            _folder: folder,
        };
        window.turn(Input::Expose);
        window
    }

    fn turn(&mut self, input: Input) {
        self.page.dispatch(input, |frame, _| Ok(frame)).unwrap();
    }

    fn press(&mut self, name: &str) {
        let node = self.page.host.find(name).unwrap();
        self.page.host.press(node).unwrap();
        self.turn(Input::Tick);
    }

    /// The window opens the panel, which reads the share.
    fn show(&mut self, active: bool) -> bool {
        let (desk, seen) = (self.desk.clone(), self.seen.clone());
        let opened = self.desk.present(active, |token| {
            let read = |share: &Share, files: &[PathBuf]| {
                let (text, link) = words(share);
                Seen {
                    title: share.title.clone(),
                    text,
                    url: link.map(str::to_owned),
                    html: share.html.clone(),
                    files: files
                        .iter()
                        .map(|file| {
                            let name = file.file_name().unwrap().to_str().unwrap();
                            (name.into(), std::fs::read_to_string(file).unwrap())
                        })
                        .collect(),
                }
            };
            let offer = desk
                .offered(|of, share, files| (of, read(share, files)))
                .unwrap();
            assert_eq!(offer.0, token);
            seen.borrow_mut().push(offer);
            Ok(())
        });
        self.turn(Input::Tick);
        opened
    }

    fn shown(&mut self, name: &str) -> (u64, Seen) {
        self.press(name);
        assert!(self.show(true), "{name}");
        self.seen.borrow_mut().pop().unwrap()
    }

    fn outcome(&mut self) -> String {
        self.turn(Input::Tick);
        self.page.host.text("outcome").unwrap()
    }
}

fn some(text: &str) -> Option<String> {
    Some(text.into())
}

fn whole() -> Seen {
    Seen {
        title: some("Trip"),
        text: some("Walk"),
        url: some("https://example.com/walk"),
        html: some("<b>Walk</b>"),
        files: ["new", "old"].map(|c| ("walk.txt".into(), c.into())).into(),
    }
}

#[test]
fn the_panel_reads_each_form_of_share() {
    let mut window = Window::open(READ);
    assert_eq!(window.page.host.text("can").unwrap(), "true true");
    let forms = [
        ("all", whole()),
        (
            "words",
            Seen {
                text: some("Walk"),
                ..Seen::default()
            },
        ),
        (
            "elsewhere",
            Seen {
                text: some("Walk"),
                ..Seen::default()
            },
        ),
        (
            "link",
            Seen {
                title: some("Write"),
                text: some("mailto:me@example.com"),
                ..Seen::default()
            },
        ),
        (
            "both",
            Seen {
                text: some("Write to mailto:me@example.com"),
                ..Seen::default()
            },
        ),
        (
            "rich",
            Seen {
                text: some("Walk"),
                html: some("<b>Walk</b>"),
                ..Seen::default()
            },
        ),
        (
            "saved",
            Seen {
                files: whole().files,
                ..Seen::default()
            },
        ),
        ("send", whole()),
    ];
    for (name, expected) in forms {
        let (token, seen) = window.shown(name);
        assert_eq!(seen, expected, "{name}");
        window.desk.end(token, Ok("completed"));
    }
}

#[test]
fn the_page_hears_how_the_share_ended() {
    let mut window = Window::open(READ);
    for outcome in ["completed", "cancelled"] {
        let (token, _) = window.shown("send");
        assert_eq!(window.outcome(), "open");
        window.desk.end(token, Ok(outcome));
        assert_eq!(window.outcome(), outcome);
    }
    // Windows reports nothing: the person closed the panel, or a receiver took the data.
    for (chosen, outcome) in [(false, "cancelled"), (true, "handoff")] {
        let (token, _) = window.shown("send");
        window.desk.asked();
        window.desk.unopened();
        assert!(!window.desk.focused(false));
        if chosen {
            window.desk.chosen();
        }
        assert_eq!(window.outcome(), "open");
        assert!(window.desk.focused(true));
        window.desk.unreported();
        assert_eq!(window.outcome(), outcome);
        // A late report belongs to a share that has ended.
        window.desk.end(token, Ok("completed"));
        assert_eq!(window.outcome(), outcome);
    }
    // The receiver of an earlier share is named late, before this panel has read anything.
    window.shown("send");
    window.desk.chosen();
    window.desk.asked();
    assert!(window.desk.focused(true));
    window.desk.unreported();
    assert_eq!(window.outcome(), "cancelled");
    window.shown("send");
    window.desk.unopened();
    assert_eq!(window.outcome(), "failed");
    window.press("send");
    assert!(!window.show(false), "the window is behind another");
    assert_eq!(window.outcome(), "failed");
}

#[test]
fn a_second_share_is_refused_while_the_panel_is_open() {
    let mut window = Window::open(READ);
    let (token, _) = window.shown("words");
    window.press("send");
    assert_eq!(window.outcome(), "failed");
    assert!(!window.show(true));
    window.desk.end(token, Ok("completed"));
    assert_eq!(window.outcome(), "failed");
    window.press("send");
    // The files wait for the window, so this share is open too.
    window.press("words");
    assert_eq!(window.outcome(), "open");
    assert!(window.show(true));
    assert_eq!(window.seen.borrow().len(), 1);
}

#[test]
fn a_share_that_cannot_be_whole_opens_no_panel() {
    let mut window = Window::open(READ);
    for name in ["missing", "relative", "local", "picture"] {
        window.press(name);
        assert!(!window.show(true), "{name}");
        assert_eq!(window.outcome(), "failed", "{name}");
    }
    let shared = window._folder.path().join("shared");
    let left = std::fs::read_dir(shared).into_iter().flatten().count();
    assert_eq!(left, 0, "a refused share keeps no copy");
    let mut window = Window::open("");
    assert_eq!(window.page.host.text("can").unwrap(), "true false");
    window.press("send");
    assert!(!window.show(true));
    assert_eq!(window.outcome(), "failed");
}

#[test]
fn the_copies_of_a_share_stay_for_a_day() {
    let folder = tempfile::tempdir().unwrap();
    let shared = folder.path().join("shared");
    std::fs::write(folder.path().join("a.txt"), "a").unwrap();
    let copy = |files: &[&str]| {
        let files: Vec<_> = files.iter().map(|f| f.to_string()).collect();
        stage(&shared, (folder.path(), READ), &files, |p| Ok(p.to_owned()))
    };
    let first = copy(&["app:/data/a.txt"]).unwrap();
    std::fs::write(folder.path().join("a.txt"), "b").unwrap();
    let second = copy(&["app:/data/a.txt"]).unwrap();
    let read = |copies: &[PathBuf]| std::fs::read_to_string(&copies[0]).unwrap();
    assert_eq!((read(&first), read(&second)), ("a".into(), "b".into()));
    std::fs::write(folder.path().join("big"), vec![0; 9 << 20]).unwrap();
    let big = "app:/data/big";
    assert!(copy(&[big]).is_ok() && copy(&[big, big]).is_err());
    std::fs::write(folder.path().join(".env"), "a").unwrap();
    assert!(copy(&["app:/data/.env"]).is_ok());
    for bad in ["app:/data/a.txt.", "app:/data/a.txt "] {
        let why = copy(&[bad]).unwrap_err();
        assert!(why.contains("not a file name on Windows"), "{why}");
    }
    prune(&shared, SystemTime::now() + KEPT / 2);
    assert!(first[0].exists());
    prune(&shared, SystemTime::now() + KEPT * 2);
    assert!(!first[0].exists() && !second[0].exists());
}
