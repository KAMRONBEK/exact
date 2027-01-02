//! Canvases of the app's own types.
use super::super::close_tests::{page_worker, plan_worker};
use super::super::origin::tests::{device, target, Pages};
use super::super::{appearance, Background};
use super::*;
use crate::desktop::wait_tests::wait;

#[cfg(feature = "surface-models")]
mod models;

const DIALS: &str = r#"type Note = { id: string, title: string }
type Seen = { level: number }
collection notes: Note key id origin:
  order (id)
component Notebook:
  state heard = "nothing"
  state ended = "nothing"
  state both = true
  state added = 0
  state level = 1
  resource seen = exactSurface("right") as shape Seen
  action hear(text: string):
    heard = text
  action end(text: string):
    ended = text
  action add:
    write notes.add(Note(title=`Note ${added}`))
    added = added + 1
  action turn:
    level = level + 1
  action tell:
    postMessage("ping", "right")
  action swap:
    both = !both
    postMessage("again", "left")
  view:
    column:
      button "Add" press=add
      button "Turn" press=turn
      button "Tell" press=tell
      button "Swap" press=swap
      text (pending(notes) ? "Reading" : `Added ${added}`)
      text `Heard ${heard}, ended ${ended}`
      text `Seen ${seen.level}`
      if both:
        canvas surface=left(level) width=100 height=40 message=hear
      canvas surface=right(7) width=100 height=40 message=hear error=end
      list virtualized=true height=200 estimated-item-height=48:
        for note in notes:
          text note.title height=48
"#;

/// The window of the test: its last page, and what it has passed to surfaces since it was asked.
struct Window<'a> {
    input: &'a Sender<Action>,
    pages: &'a mut Pages,
    page: Frame,
    passed: Vec<Pass>,
}
impl Window<'_> {
    /// Reads what the window hears next: a page, or what it passes to surfaces.
    fn next(&mut self) -> Option<Frame> {
        let next = wait(self.pages.next()).flatten();
        let mut frame = next.expect("the window shows no such page").unwrap();
        let passed = std::mem::take(&mut frame.drawn);
        if passed.is_empty() {
            return Some(frame);
        }
        self.passed.extend(passed);
        None
    }
    fn present(&mut self, page: Frame) {
        self.input.send(Action::Presented(page.receipt.id)).unwrap();
        self.page = page;
    }
    fn until(&mut self, ready: impl Fn(&Frame) -> bool) {
        loop {
            if let Some(page) = self.next() {
                self.present(page);
                if ready(&self.page) {
                    return;
                }
            }
        }
    }
    fn shows(&mut self, text: &str) {
        self.until(|page| target(page, text).is_some());
    }
    fn press(&mut self, button: &str) {
        let button = target(&self.page, button).unwrap();
        self.input.send(Action::Press(button)).unwrap();
    }
    fn says(&self, (key, name): &(Key, String), said: Said) {
        let name = name.as_str().into();
        let event = Box::new(Event::Said {
            key: *key,
            name,
            said,
        });
        self.input.send(Action::Drawn(event)).unwrap();
    }
    /// The colours of the boxes of 20 by 10, and the last argument of each canvas.
    fn colours(&self) -> [Vec<u32>; 2] {
        let packets = self.page.controls.iter().filter_map(|c| c.drawn.as_ref());
        [
            boxes(&self.page),
            packets.map(|p| colour(&p.args)).collect(),
        ]
    }
    fn canvases(&self) -> Vec<(Key, String)> {
        let drawn = self.page.controls.iter().filter_map(|c| {
            let name = c.drawn.as_ref()?.name.clone();
            Some(((c.target.node, c.target.generation), name))
        });
        drawn.collect()
    }
    /// What the surfaces heard since the last call.
    fn heard(&mut self) -> Vec<String> {
        let passed = std::mem::take(&mut self.passed).into_iter();
        let words = passed.map(|pass| match pass {
            Pass::Close(key) => format!("close {key:?}"),
            Pass::Args(key, _) => format!("args {key:?}"),
            Pass::Text(name, text) => format!("{name} {text}"),
            #[cfg(feature = "surface-models")]
            Pass::Model(key, _) => format!("model {key:?}"),
        });
        words.collect()
    }
}

fn boxes(page: &Frame) -> Vec<u32> {
    let Some(Background::Fills(fills)) = &page.background else {
        return Vec::new();
    };
    let fills = fills.iter().filter(|q| (q.rect.w, q.rect.h) == (20, 10));
    fills.map(|q| q.rgba).collect()
}

fn colour(args: &[u8]) -> u32 {
    u32::from_be_bytes(*args.last_chunk().unwrap())
}

fn designed(design: &str, source: &str) -> exact_plan::Plan {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("app.forma"), design).unwrap();
    let entry = root.path().join("app.contract");
    std::fs::write(&entry, source).unwrap();
    contract::compile_path(&entry).unwrap()
}

#[test]
fn seeded_canvases_beside_a_collection_live_apart_from_its_rows() {
    let root = tempfile::tempdir().unwrap();
    let app = r#"{"app":{"id":"com.exact.notebook","name":"Notebook"},
        "surfaces":{"left":"dials::Left","right":"dials::Right"}}"#;
    std::fs::write(root.path().join("app.json"), app).unwrap();
    device(root.path(), DIALS, Default::default(), |input, pages| {
        let mut window = Window {
            input,
            pages,
            page: Frame::default(),
            passed: Vec::new(),
        };
        window.shows("Added 0");
        let canvases = window.canvases();
        let [left, right] = &canvases[..] else {
            panic!("{} canvases", canvases.len())
        };
        assert_eq!([&*left.1, &*right.1], ["left", "right"]);

        // New rows leave both canvases as they are.
        for added in 1..4 {
            window.press("Add");
            let row = format!("Note {}", added - 1);
            window.until(|page| {
                target(page, &format!("Added {added}")).is_some() && target(page, &row).is_some()
            });
        }
        assert_eq!(window.canvases(), canvases);
        assert_eq!(window.heard(), [""; 0]);

        // Each hears its own arguments and messages, and the app hears each apart.
        window.says(left, Said::Message(Message::new("from the left")));
        window.shows("Heard from the left, ended nothing");
        window.says(right, Said::Record(r#"{"level":5}"#.into()));
        window.shows("Seen 5");
        window.press("Tell");
        window.press("Turn");
        window.says(right, Said::Failed("no device".into()));
        window.shows("Heard from the left, ended no device");
        let args = format!("args {:?}", left.0);
        assert_eq!(window.heard(), ["right ping", &*args]);

        // One leaves and the other stays.
        window.press("Swap");
        window.until(|page| page.controls.iter().filter(|c| c.drawn.is_some()).count() == 1);
        window.says(left, Said::Message(Message::new("too late")));
        window.says(right, Said::Message(Message::new("still here")));
        window.shows("Heard still here, ended no device");
        assert_eq!(window.canvases(), [right.clone()]);
        let close = format!("close {:?}", left.0);
        assert_eq!(window.heard(), [&*close, "left again"]);

        // A message reaches the canvas that its own action shows.
        window.press("Swap");
        window.until(|page| page.controls.iter().filter(|c| c.drawn.is_some()).count() == 2);
        assert_eq!(window.heard(), [""; 0]);
        assert!(window.next().is_none());
        assert_eq!(window.heard(), ["left again"]);
        assert_ne!(window.canvases()[0].0, left.0);
    });
}

/// Two windows of a launch share the save of a game.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_canvas_waits_for_the_one_that_left_another_window() {
    let closing = Closing::default();
    let [first, second] = [(); 2].map(|()| {
        let mut app = App::default();
        app.closing = closing.clone();
        app
    });
    let packet = Packet {
        name: "arena".into(),
        args: Vec::new(),
        pans: 0,
        holds: false,
        clips: false,
    };
    let (_ends, ended) = channel();
    let key = Key::default();
    let live = first.open(key, &packet, &channel().0, false);
    live.ended.replace(Some(ended));
    first.live.borrow_mut().push(live);
    first.pass(vec![Pass::Close(key)]);
    assert_eq!(second.before("attic").len(), 0);
    assert_eq!(second.before("arena").len(), 1);
    // Nothing waits twice, and the list does not grow with each canvas that comes and goes.
    assert!(closing.borrow().is_empty());
}

const CUES: &str = r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component Notebook:
  state turns = 0
  state cued = false
  action turn:
    turns = turns + 1
  action cue:
    cued = true
    postMessage("go", "right")
    close()
  task waiting when turns > 0:
    after(20, cue)
  view:
    column:
      button "Turn" press=turn
      text `Turn ${turns}`
      if cued:
        canvas surface=right width=100 height=40
      list virtualized=true height=200 estimated-item-height=48:
        for note in notes:
          text note.id height=48
"#;

#[test]
fn seeded_a_message_waits_for_a_canvas_that_a_page_in_flight_holds_back() {
    let root = tempfile::tempdir().unwrap();
    let app = r#"{"app":{"id":"com.exact.notebook","name":"Notebook"},
        "surfaces":{"left":"dials::Left","right":"dials::Right"}}"#;
    std::fs::write(root.path().join("app.json"), app).unwrap();
    device(root.path(), CUES, Default::default(), |input, pages| {
        let mut window = Window {
            input,
            pages,
            page: Frame::default(),
            passed: Vec::new(),
        };
        window.shows("Turn 0");
        window.press("Turn");
        let flying = loop {
            let page = window.next().expect("no surface has a message yet");
            if target(&page, "Turn 1").is_some() {
                break page;
            }
            window.present(page);
        };
        // The timer runs before the window has painted the page. Its other command goes out at once.
        while window.next().is_none_or(|page| !page.closes) {}
        window.present(flying);
        window.until(|page| page.controls.iter().any(|c| c.drawn.is_some()));
        assert_eq!(window.heard(), [""; 0]);
        assert!(window.next().is_none());
        assert_eq!(window.heard(), ["right go"]);
    });
}

/// A message waits for its canvas in a window without a collection too.
#[test]
fn seeded_a_message_waits_for_its_canvas_in_a_plain_window() {
    let source = r#"component App:
  state turns = 0
  state cued = false
  state heard = "nothing"
  action turn:
    turns = turns + 1
  action cue:
    cued = true
    postMessage("go", "right")
    close()
  action hear(text: string):
    heard = text
    postMessage(`heard ${text}`, "right")
  task waiting when turns > 0:
    after(20, cue)
  view:
    column:
      button "Turn" press=turn
      text `Turn ${turns}, heard ${heard}`
      if cued:
        canvas surface=right width=100 height=40 message=hear error=hear
"#;
    page_worker(source, |input, pages| {
        let mut window = Window {
            input,
            pages,
            page: Frame::default(),
            passed: Vec::new(),
        };
        window.shows("Turn 0, heard nothing");
        window.press("Turn");
        let flying = loop {
            let page = window.next().expect("no surface has a message yet");
            if target(&page, "Turn 1, heard nothing").is_some() {
                break page;
            }
            window.present(page);
        };
        // The timer runs before the window has painted the page. Its other command goes out at once.
        while window.next().is_none_or(|page| !page.closes) {}
        window.present(flying);
        window.until(|page| page.controls.iter().any(|c| c.drawn.is_some()));
        assert_eq!(window.heard(), [""; 0]);
        assert!(window.next().is_none());
        assert_eq!(window.heard(), ["right go"]);

        // The actions of the canvas answer its surface.
        let right = window.canvases().remove(0);
        for (said, text) in [
            (Said::Message(Message::new("tick")), "tick"),
            (Said::Failed("tock".into()), "tock"),
        ] {
            window.says(&right, said);
            window.shows(&format!("Turn 1, heard {text}"));
            assert!(window.next().is_none());
            assert_eq!(window.heard(), [format!("right heard {text}")]);
        }
    });
}

/// Each canvas has the colour of the box before it, which names the same token.
#[test]
fn seeded_a_canvas_gets_the_colour_of_the_box_beside_it() {
    let design = "forma t

theme
  AccentColor = light-dark(#0055cc, #66aaff)
  board = light-dark(#fafafa, oklch(0.3 0.04 250))
";
    let source = r#"component App:
  action scheme(name: string):
    setScheme(name)
  view:
    column:
      button "Dark" press=scheme("dark")
      button "System" press=scheme("system")
      Pairs()
      column color-scheme="dark" accent-color="light-dark(#123456, #987654)":
        Pairs()

component Pairs:
  view:
    column:
      box width=20 height=10 background-color="board"
      canvas surface=left(tint=color("board")) width=20 height=10
      box width=20 height=10 background-color="LinkText"
      canvas surface=left(tint=color("LinkText")) width=20 height=10
      box width=20 height=10 background-color="AccentColor"
      canvas surface=left(tint=color("AccentColor")) width=20 height=10
"#;
    plan_worker(designed(design, source), |input, pages| {
        let mut window = Window {
            input,
            pages,
            page: Frame::default(),
            passed: Vec::new(),
        };
        window.shows("Dark");
        let [first, drawn] = window.colours();
        assert_eq!(drawn[..5], first[..5]);
        assert_eq!(
            [first[0], first[3], first[4]],
            [0xfafafaff, 0x1e2f41ff, 0x987654ff]
        );
        // The nearest `accent-color` comes before the design's own `AccentColor`. A box does not
        // follow it yet.
        assert_eq!([drawn[5], first[5]], [0x987654ff, 0x66aaffff]);

        // The canvases of the page hear each new scheme once. Those that are always dark hear nothing.
        let page: Vec<_> = window.canvases()[..3].iter().map(|(key, _)| *key).collect();
        let system = |dark| {
            Action::Appearance(appearance::System {
                dark,
                ..Default::default()
            })
        };
        let press = |window: &Window, name| Action::Press(target(&window.page, name).unwrap());
        for (action, board) in [
            (press(&window, "Dark"), 0x1e2f41ff),
            (press(&window, "System"), 0xfafafaff),
            (system(true), 0x1e2f41ff),
            (system(false), 0xfafafaff),
        ] {
            window.input.send(action).unwrap();
            window.until(|page| !boxes(page).is_empty());
            assert!(window.next().is_none());
            let passed = std::mem::take(&mut window.passed).into_iter();
            let (keys, drawn): (Vec<_>, Vec<_>) = passed
                .map(|pass| match pass {
                    Pass::Args(key, args) => (key, colour(&args)),
                    _ => panic!("only colours changed"),
                })
                .unzip();
            let shown = boxes(&window.page);
            assert_eq!(keys, page);
            assert_eq!(drawn, shown[..3]);
            assert_eq!(drawn[0], board);
            assert_eq!(shown[3..], first[3..]);
        }
    });
}

/// A mode and a dial of the design reach a canvas with the page that shows them on its box, each
/// once. A canvas with no box to repaint hears them too.
#[test]
fn seeded_a_canvas_follows_a_mode_and_a_dial_with_its_box() {
    let design = "forma t

axes
  palette = calm | vivid

dials
  hue: number = 295 in 0..360 step=1 runtime

theme
  board = light-dark(#fafafa, oklch(0.3 0.04 250))
    when palette=vivid: light-dark(oklch(0.9 0.1 120), #000000)
  ink = oklch(0.54 0.11 hue)
";
    let source = r#"component App:
  action more:
    setMode("palette", "vivid")
  action turn:
    setDial("hue", 40)
  action dark:
    setScheme("dark")
  view:
    column:
      button "More" press=more
      button "Turn" press=turn
      button "Dark" press=dark
      BOXES
      canvas surface=left(tint=color("board")) width=20 height=10
      canvas surface=left(tint=color("ink")) width=20 height=10
"#;
    let boxed = "box width=20 height=10 background-color=\"board\"
      box width=20 height=10 background-color=\"ink\"";
    let mut runs = Vec::new();
    for boxed in [boxed, "text \"Alone\""] {
        let source = source.replace("BOXES", boxed);
        plan_worker(designed(design, &source), |input, pages| {
            let mut window = Window {
                input,
                pages,
                page: Frame::default(),
                passed: Vec::new(),
            };
            window.shows("Dark");
            let [shown, drawn] = window.colours();
            if !shown.is_empty() {
                assert_eq!(drawn, shown);
            }
            let [board, ink] = [0, 1].map(|at| window.canvases()[at].0);
            let mut now = drawn;
            let mut run = vec![now.clone()];
            for (press, changed) in [("More", board), ("Turn", ink), ("Dark", board)] {
                window.press(press);
                while window.passed.is_empty() {
                    if let Some(page) = window.next() {
                        window.present(page);
                    }
                }
                let [Pass::Args(key, args)] = &window.passed[..] else {
                    panic!("{press}: the surfaces heard {:?}", window.heard())
                };
                assert_eq!(*key, changed, "{press}");
                now[usize::from(*key == ink)] = colour(args);
                window.passed.clear();
                let shown = boxes(&window.page);
                if !shown.is_empty() {
                    assert_eq!(now, shown, "{press}");
                }
                run.push(now.clone());
            }
            runs.push(run);
        });
    }
    assert_eq!(runs[0], runs[1]);
}

/// The desktop's accent is `AccentColor` where neither the design nor an `accent-color` gives one.
/// A box, a canvas and the ink on the accent agree, and a new accent reaches them with one page.
#[test]
fn seeded_a_canvas_and_its_box_take_the_accent_of_the_desktop() {
    let source = r##"component App:
  view:
    column:
      text "Ready"
      Pair()
      column accent-color="#123456":
        column accent-color="auto":
          Pair()

component Pair:
  view:
    column:
      box width=20 height=10 background-color="AccentColor"
      canvas surface=left(tint=color("AccentColor")) width=20 height=10
      box width=20 height=10 background-color="AccentColorText"
      canvas surface=left(tint=color("AccentColorText")) width=20 height=10
"##;
    const BLACK: u32 = 0x000000ff;
    const WHITE: u32 = 0xffffffff;
    let own = "forma t\n\ntheme\n  AccentColor = -exact-platform-color(ios systemTealColor, light-dark(#ffffff, #0055cc))\n  AccentColorText = #fefefe\n";
    let none = "forma t\n\ntheme\n  board = #fafafa\n";
    for (design, first, second) in [
        (own, [0x0055ccff, 0xfefefeff], None),
        (
            "forma t\n\ntheme\n  AccentColor = #0055cc\n",
            [0x0055ccff, WHITE],
            None,
        ),
        (none, [0xffcc00ff, BLACK], Some([0x9141acff, WHITE])),
    ] {
        plan_worker(designed(design, source), |input, pages| {
            let mut window = Window {
                input,
                pages,
                page: Frame::default(),
                passed: Vec::new(),
            };
            // A page has its boxes only when one of them changed, so the scheme changes too.
            let accent = |rgba| {
                let system = appearance::System {
                    dark: true,
                    accent: Some(rgba),
                    ..Default::default()
                };
                input.send(Action::Appearance(system)).unwrap();
            };
            accent(0xffcc00ff);
            window.until(|page| page.palette.dark);
            let twice = |pair: [u32; 2]| [pair, pair].concat();
            assert_eq!(window.colours(), [twice(first), twice(first)]);
            let Some(second) = second else { return };
            assert!(window.next().is_none());
            window.passed.clear();
            accent(0x9141acff);
            window.until(|page| !boxes(page).is_empty());
            assert!(window.next().is_none());
            let heard = window.passed.iter().map(|pass| match pass {
                Pass::Args(_, args) => colour(args),
                _ => panic!("only colours changed"),
            });
            assert_eq!(heard.collect::<Vec<_>>(), twice(second));
            assert_eq!(boxes(&window.page), twice(second));
        });
    }
}

/// A token with a colour of another platform is its fallback here, in a box and in a canvas.
#[test]
fn seeded_a_canvas_gets_the_fallback_of_a_platform_colour_as_its_box_does() {
    let design = "forma t

theme
  board = -exact-platform-color(ios systemTealColor, macos systemTealColor, light-dark(#30b0c7, #40c8e0))
";
    let source = r#"component App:
  view:
    column:
      text "Ready"
      box width=20 height=10 background-color="board"
      canvas surface=left(tint=color("board")) width=20 height=10
      column color-scheme="dark":
        box width=20 height=10 background-color="board"
        canvas surface=left(tint=color("board")) width=20 height=10
"#;
    plan_worker(designed(design, source), |input, pages| {
        let mut window = Window {
            input,
            pages,
            page: Frame::default(),
            passed: Vec::new(),
        };
        window.shows("Ready");
        let colours = vec![0x30b0c7ff, 0x40c8e0ff];
        assert_eq!(window.colours(), [colours.clone(), colours]);
    });
}

/// A state that changes an argument and the scheme around the canvas reaches the surface as one,
/// before the message of the same action.
#[test]
fn seeded_a_canvas_hears_a_state_and_its_scheme_together() {
    let source = r#"component App:
  state night = false
  state turns = 0
  action hear(text: string):
    night = true
    postMessage("dark now", "left")
  action turn:
    turns = turns + 1
  view:
    column:
      button "Turn" press=turn
      text `Turn ${turns}`
      column color-scheme=(night ? "dark" : "light"):
        box width=20 height=10 background-color="board"
        canvas surface=left(night=night, tint=color("board")) width=20 height=10 message=hear
"#;
    let design = "forma t\n\ntheme\n  board = light-dark(#fafafa, #1e2f41)\n";
    plan_worker(designed(design, source), |input, pages| {
        let mut window = Window {
            input,
            pages,
            page: Frame::default(),
            passed: Vec::new(),
        };
        window.shows("Turn 0");
        window.press("Turn");
        let flying = loop {
            let page = window.next().expect("no argument has changed yet");
            if target(&page, "Turn 1").is_some() {
                break page;
            }
            window.present(page);
        };
        // The surface speaks before the window has painted the page.
        let left = window.canvases().remove(0);
        window.says(&left, Said::Message(Message::new("dusk")));
        window.present(flying);
        window.until(|page| boxes(page) == [0x1e2f41ff]);
        assert!(window.next().is_none());
        let [Pass::Args(key, args), Pass::Text(..)] = &window.passed[..] else {
            panic!("the surface heard {:?}", window.heard())
        };
        assert_eq!((*key, colour(args)), (left.0, 0x1e2f41ff));
    });
}

#[test]
fn a_game_beside_a_collection_hears_that_there_is_no_sensor() {
    let root = tempfile::tempdir().unwrap();
    let app = r#"{"app":{"id":"com.exact.shaken","name":"Shaken"},"worlds":{"arena":"my-game"}}"#;
    std::fs::write(root.path().join("app.json"), app).unwrap();
    let source = r#"type Note = { id: string }
collection notes: Note key id origin:
  order (id)
component App:
  mutation answer as shape string
  action ask:
    send answer = requestPermission("accelerometer", "arena")
  view:
    column:
      canvas surface=arena() width=100 height=40
      button "Shake" press=ask
      text `Sensor ${answer ?? "unasked"}`
      list virtualized=true height=200 estimated-item-height=48:
        for note in notes:
          text note.id height=48
"#;
    device(root.path(), source, Default::default(), |input, pages| {
        let mut window = Window {
            input,
            pages,
            page: Frame::default(),
            passed: Vec::new(),
        };
        window.shows("Sensor unasked");
        window.press("Shake");
        window.shows("Sensor unavailable");
    });
}
