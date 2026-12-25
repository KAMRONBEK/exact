//! Load an app as the packaged program does, without a window.
#![allow(dead_code)]
use exact_plan::Plan;
use exact_windows::{place::Place, tree::Watch, Display, Input};
use exact_windows_api::{admit, describe, encode, App, Art};
use exact_windows_app::{check, saved::Folder, Notify, Standard};
use std::{
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};

/// The window that every test opens, in layout pixels.
pub const SIZE: (u32, u32) = (400, 400);

/// Pack `source` with the test picture, load it as the program does, and show it.
pub fn open(source: &str) -> Display<Standard> {
    waking(source, || {})
}

pub fn waking(source: &str, wake: impl Fn() + Send + Sync + 'static) -> Display<Standard> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-images");
    let app = describe(&root, false).unwrap();
    launch(&root, app, contract::compile(source).unwrap(), None, wake)
}

/// Open a page that asks `place` for the date and the languages.
pub fn placed(source: &str, place: fn() -> Result<Place, String>) -> Display<Standard> {
    placed_plan(contract::compile(source).unwrap(), place)
}

pub fn placed_plan(plan: Plan, place: fn() -> Result<Place, String>) -> Display<Standard> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../apps/apple-images");
    let app = describe(&root, false).unwrap();
    begin(&root, app, plan, |page| page.place = Some(place), || {})
}

/// Pack and start an app that keeps what it saves in `folder`.
pub fn launch(
    root: &Path,
    app: App,
    plan: Plan,
    folder: Option<(&Path, Notify)>,
    wake: impl Fn() + Send + Sync + 'static,
) -> Display<Standard> {
    let keep = |page: &mut Standard| {
        if let Some((folder, notify)) = folder {
            let folder = Folder::open(folder.into()).unwrap().expect("a free folder");
            page.keep(folder, notify).unwrap();
        }
    };
    begin(root, app, plan, keep, wake)
}

fn begin(
    root: &Path,
    app: App,
    plan: Plan,
    prepare: impl FnOnce(&mut Standard),
    wake: impl Fn() + Send + Sync + 'static,
) -> Display<Standard> {
    let runner = admit(&plan, &app).unwrap();
    let art = Art::collect(root, &plan).unwrap();
    let bytes = encode(&app, &plan, &art).unwrap();
    let (_, plan, mut page) = check(&bytes, runner).unwrap();
    prepare(&mut page);
    let mut display = Display::with_calls(plan, page, SIZE, 96, wake).unwrap();
    show(&mut display);
    display
}

pub fn send(display: &mut Display<Standard>, input: Input) {
    let message = display.targets().capture(input);
    assert!(display.deliver(message, |frame, _| Ok(frame)).unwrap());
}

pub fn show(display: &mut Display<Standard>) {
    send(display, Input::Expose);
}

pub fn bounds(display: &Display<Standard>, name: &str) -> [i32; 4] {
    let host = &display.host;
    let mut at = host.find(name);
    let node = host.view().snapshot.item(at.unwrap()).unwrap().node;
    let (mut x, mut y) = (0., 0.);
    while let Some(id) = at {
        let node = host.view().snapshot.item(id).unwrap().node;
        (x, y) = (x + node.x, y + node.y);
        at = host.view().snapshot.parent(id);
    }
    [x, y, node.width, node.height].map(|n| n.round() as i32)
}

pub fn pixel(display: &Display<Standard>, x: i32, y: i32) -> u32 {
    let frame = &display.host.presented().unwrap().frame;
    frame.pixel(x, y).unwrap() & 0xffffff
}

/// Each colour in a box, and how many pixels have it.
pub fn colours(display: &Display<Standard>, [x, y, w, h]: [i32; 4]) -> Vec<(u32, usize)> {
    let mut found = std::collections::BTreeMap::new();
    for (x, y) in (y..y + h).flat_map(|y| (x..x + w).map(move |x| (x, y))) {
        *found.entry(pixel(display, x, y)).or_insert(0) += 1;
    }
    found.into_iter().collect()
}

pub fn count(display: &Display<Standard>, name: &str, colour: u32) -> usize {
    let all = colours(display, bounds(display, name));
    all.iter()
        .find(|(c, _)| *c == colour)
        .map_or(0, |(_, n)| *n)
}

/// Press and release over the middle of a node.
pub fn click(display: &mut Display<Standard>, name: &str) {
    let (x, y) = middle(display, name);
    press(display, x, y);
}

pub fn press(display: &mut Display<Standard>, x: i32, y: i32) {
    send(display, Input::Down(x, y));
    send(display, Input::Up(x, y));
    show(display);
}

/// The middle of a control as the last frame drew it.
pub fn middle(display: &Display<Standard>, name: &str) -> (i32, i32) {
    let id = display.host.find(name).unwrap();
    let shown = display.host.presented().unwrap();
    let control = shown.controls.iter().find(|c| c.node == id);
    let r = control
        .unwrap_or_else(|| panic!("{name} is not shown"))
        .rect;
    (r.x + r.w / 2, r.y + r.h / 2)
}

/// A page whose functions answer from another thread.
pub struct Page {
    pub display: Display<Standard>,
    watch: Watch,
    pub woken: mpsc::Receiver<()>,
}

impl Page {
    pub fn open(launch: impl FnOnce(Box<dyn Fn() + Send + Sync>) -> Display<Standard>) -> Self {
        let (send, woken) = mpsc::channel();
        let mut display = launch(Box::new(move || {
            let _ = send.send(());
        }));
        let watch = display.targets().watch();
        show(&mut display);
        Self {
            display,
            watch,
            woken,
        }
    }

    /// Wait for a function's answer to reach the page.
    pub fn says(&mut self, text: &str) {
        let start = Instant::now();
        loop {
            send(&mut self.display, Input::Tick);
            show(&mut self.display);
            let tree = self.watch.tree();
            if tree.items.iter().any(|e| e.name.contains(text)) {
                return;
            }
            let limit = Duration::from_secs(20);
            let answer = self.woken.recv_timeout(limit);
            let late = answer.is_err() || start.elapsed() > limit;
            assert!(!late, "no {text:?} in {:?}", tree.items);
        }
    }
}
