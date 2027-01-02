//! Pages in a real window. WebKit runs here without its own sandbox when the system has none.
use super::*;
use gtk4::{gdk, Window};
use std::{
    io::{Read as _, Write as _},
    process::{Command, Stdio},
    sync::{mpsc, Mutex},
    time::{Duration, Instant},
};

#[path = "display_tests/decides.rs"]
mod decides;

const APP: &str = r#"component App:
  state loads = 0
  state said = "nothing"
  action loaded:
    loads = loads + 1
  action heard(text: string):
    said = text
  action post:
    postMessage("hello", "deck")
  action finish:
    postMessage("finish", "deck")
  action finished:
    said = "closed"
  action again:
    reload("mail")
  view:
    scroll width="100%" height="100%":
      text "Above"
      iframe id="mail" "/mail.html" sandbox="" load=loaded width="100%"
      text `Loads ${loads}`
      iframe id="deck" "/deck.html" sandbox="allow-scripts" message=heard close=finished width="100%"
      text `Said ${said}`
      button "Post" press=post
      button "Again" press=again
      button "Finish" press=finish
      column height=600 flex-shrink=0
        text "End"
"#;
const MAIL: &str = r#"<style>body{margin:0;height:60px;background:#00ff00}</style><body><script>document.body.style.background = "red"</script>"#;
const DECK: &str = r#"<style>body{margin:0;height:80px;background:#0000ff}</style><input style="width:90%;height:30px" onfocus="parent.postMessage('focus', '*')" onkeydown="if (event.key == 'x') parent.postMessage('typed', '*')"><script>
addEventListener("mousedown", () => parent.postMessage("press", "*"));
addEventListener("message", event => { if (event.source !== null) return; if (event.data == "finish") return close(); parent.postMessage("heard " + event.data, "*"); location = "about:blank"; });
</script>"#;

/// Every widget of the window, in order.
fn widgets(window: &Window) -> Vec<Widget> {
    let mut found = Vec::new();
    let mut next = Vec::from_iter(window.child());
    while let Some(widget) = next.pop() {
        next.extend(std::iter::successors(widget.last_child(), |w| {
            w.prev_sibling()
        }));
        found.push(widget);
    }
    found
}

fn window() -> Option<Window> {
    Window::list_toplevels().pop().and_downcast()
}

fn text(start: &str) -> Option<String> {
    let labels = widgets(&window()?).into_iter();
    let mut texts = labels.filter_map(|w| Some(w.downcast::<Label>().ok()?.text()));
    texts.find(|t| t.starts_with(start)).map(String::from)
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let start = Instant::now();
    while !done() {
        if start.elapsed() >= Duration::from_secs(10) {
            // The presenter returns when its window closes, and the test then fails.
            window().inspect(|window| window.close());
            panic!("{what}");
        }
        glib::timeout_future(Duration::from_millis(20)).await;
    }
}

/// Wait for a condition in a page.
async fn settles(tab: &Tab, condition: &'static str) {
    let start = Instant::now();
    while tab.run(condition).await != Some(1.) {
        assert!(start.elapsed() < Duration::from_secs(10), "{condition}");
        glib::timeout_future(Duration::from_millis(20)).await;
    }
}

async fn says(expected: &str) {
    let start = expected.split(' ').next().unwrap();
    let mut last = None;
    until(expected, || {
        let now = text(start);
        if now != last {
            eprintln!("{now:?}");
            last = now.clone();
        }
        now.as_deref() == Some(expected)
    })
    .await;
}

/// The colour that the window shows at a place in it.
fn pixel(window: &Window, x: f32, y: f32) -> [u8; 3] {
    let paintable = gtk4::WidgetPaintable::new(Some(window));
    let snapshot = gtk4::Snapshot::new();
    let (w, h) = (window.width(), window.height());
    paintable.snapshot(&snapshot, w.into(), h.into());
    let area = gtk4::graphene::Rect::new(0., 0., w as f32, h as f32);
    let Some(node) = snapshot.to_node() else {
        return [0; 3]; // The window has not drawn yet.
    };
    let texture = window.renderer().unwrap().render_texture(node, Some(&area));
    let mut pixels = vec![0; (w * h * 4) as usize];
    gdk::prelude::TextureExtManual::download(&texture, &mut pixels, w as usize * 4);
    let at = (y as i32 * w + x as i32) as usize * 4;
    [pixels[at + 2], pixels[at + 1], pixels[at]]
}

async fn xdotool(args: &[&str]) -> String {
    let mut run = Command::new("xdotool");
    let mut child = run.args(args).stdout(Stdio::piped()).spawn().unwrap();
    until("xdotool", || child.try_wait().unwrap().is_some()).await;
    std::io::read_to_string(child.stdout.unwrap()).unwrap()
}

/// Move the real pointer into a widget or type a key.
async fn input(window: &Window, at: Option<(&Widget, f32, f32)>, args: &[&str]) {
    // The name of the window becomes its number on the display.
    let known = |window: &Window| Some(window.title()?.strip_prefix("Window ")?.to_owned());
    while known(window).is_none() {
        let title = format!("Reader-{}", std::process::id());
        window.set_title(Some(&title));
        glib::timeout_future(Duration::from_millis(50)).await;
        let found = xdotool(&["search", "--onlyvisible", "--name", &title]).await;
        if let Some(id) = found.lines().next() {
            window.set_title(Some(&format!("Window {id}")));
        }
    }
    let id = known(window).unwrap();
    if let Some((widget, x, y)) = at {
        let place = gtk4::graphene::Point::new(x, y);
        let place = widget.compute_point(window, &place).unwrap();
        let (dx, dy) = window.surface_transform();
        let x = (f64::from(place.x()) + dx).round().to_string();
        let y = (f64::from(place.y()) + dy).round().to_string();
        xdotool(&["mousemove", "--window", &id, &x, &y]).await;
    } else if let Err(seen) = crate::desktop::focus::give(window).await {
        // As in `until`, the closed window ends the test.
        window.close();
        panic!("{seen}");
    }
    xdotool(args).await;
}

fn readers(window: &Window) -> Vec<Widget> {
    let mut found = widgets(window);
    found.retain(|w| w.has_css_class("exact-reader"));
    found
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool and WebKitGTK 6"]
fn seeded_documents_show_between_native_text_and_talk_with_the_app() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("mail.html"), MAIL).unwrap();
    std::fs::write(root.path().join("deck.html"), DECK).unwrap();
    let plan = contract::compile(APP).unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    let bytes = api::encode(&app, &plan).unwrap();
    let (app, plan) = api::decode(&bytes).unwrap();
    let passed = Rc::new(Cell::new(false));
    let done = passed.clone();
    glib::spawn_future_local(async move {
        says("Loads 1").await;
        let window = window().unwrap();
        let [mail, deck] = readers(&window).try_into().unwrap();
        until("the heights of the documents", || {
            (mail.height(), deck.height()) == (60, 80)
        })
        .await;
        // The passive document keeps its colour, since its script did not run.
        let colour = |w: &Widget| {
            let place = gtk4::graphene::Point::new(300., 50.);
            let place = w.compute_point(&window, &place).unwrap();
            pixel(&window, place.x(), place.y())
        };
        until("the passive page", || colour(&mail) == [0, 255, 0]).await;
        until("the page with scripts", || colour(&deck) == [0, 0, 255]).await;

        input(&window, Some((&deck, 300., 60.)), &["click", "1"]).await;
        says("Said press").await;

        let press = |name: &str| {
            let mut found = widgets(&window).into_iter();
            let button =
                found.find(|w| w.is::<gtk4::Button>() && widget_text(w).as_deref() == Some(name));
            button.unwrap().downcast::<gtk4::Button>().unwrap()
        };
        press("Post").emit_clicked();
        says("Said heard hello").await;
        press("Again").emit_clicked();
        says("Loads 2").await;

        // Tab goes from the passive page into the field of the other one, and out again.
        mail.grab_focus();
        input(&window, None, &["key", "Tab"]).await;
        says("Said focus").await;
        input(&window, None, &["key", "x"]).await;
        says("Said typed").await;
        let post = press("Post");
        input(&window, None, &["key", "Tab"]).await;
        until("Tab leaves the page", || post.has_focus()).await;
        input(&window, None, &["key", "shift+Tab"]).await;
        says("Said focus").await;
        input(&window, None, &["key", "shift+Tab"]).await;
        until("Shift+Tab leaves the page", || mail.has_focus()).await;

        // The wheel over a page moves the page of the app.
        let top = || mail.compute_bounds(&window).unwrap().y();
        let before = top();
        input(
            &window,
            Some((&mail, 300., 30.)),
            &["click", "5", "click", "5"],
        )
        .await;
        until("the page scrolls", || top() < before).await;

        press("Finish").emit_clicked();
        says("Said closed").await;
        done.set(true);
        window.close();
    });
    super::super::super::start::show::<false, ()>(app, plan, Default::default(), false, |_| Ok(()))
        .unwrap();
    assert!(passed.get());
}

#[gtk4::test]
#[ignore = "requires an isolated display with WebKitGTK 6"]
fn a_frame_that_asks_for_the_height_of_its_document_gets_what_it_has_without_asking() {
    let page = |height| {
        format!("data:text/html,<style>body{{margin:0;height:{height}px}}</style>{height}")
    };
    let frame = r#"iframe page sandbox="" width=300 max-height=240"#;
    let source = format!(
        "component App:\n  state page = \"{}\"\n  action grow:\n    page = \"{}\"\n  action fill:\n    page = \"{}\"\n  view:\n    column align-items=\"start\":\n      {frame}\n      {frame} frame-sizing=\"content-height\"\n      button \"Grow\" press=grow\n      button \"Fill\" press=fill\n",
        page(60),
        page(180),
        page(480),
    );
    let plan = contract::compile(&source).unwrap();
    let root = tempfile::tempdir().unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    let passed = Rc::new(Cell::new(false));
    let done = passed.clone();
    glib::spawn_future_local(async move {
        until("the window", || {
            window().is_some_and(|w| readers(&w).len() == 2)
        })
        .await;
        let window = window().unwrap();
        for (press, height) in [(None, 60), (Some("Grow"), 180), (Some("Fill"), 240)] {
            if let Some(name) = press {
                let mut found = widgets(&window).into_iter();
                let button = found
                    .find(|w| w.is::<gtk4::Button>() && widget_text(w).as_deref() == Some(name));
                let button = button.unwrap().downcast::<gtk4::Button>().unwrap();
                button.emit_clicked();
            }
            until("the height of the document in both frames", || {
                let heights: Vec<_> = readers(&window).iter().map(Widget::height).collect();
                heights == [height; 2]
            })
            .await;
        }
        done.set(true);
        window.close();
    });
    super::super::super::start::show::<false, ()>(app, plan, Default::default(), false, |_| Ok(()))
        .unwrap();
    assert!(passed.get());
}

#[gtk4::test]
#[ignore = "requires an isolated display with WebKitGTK 6"]
fn a_document_without_scripts_takes_the_focus_as_before_after_it_was_hidden() {
    let source = r#"component App:
  state open = true
  action toggle:
    open = !open
  view:
    column:
      button "Toggle" press=toggle
      iframe "data:text/html,Plain" sandbox="" width=300 height=60 visibility=(open ? "visible" : "hidden")
"#;
    let plan = contract::compile(source).unwrap();
    let root = tempfile::tempdir().unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    let passed = Rc::new(Cell::new(false));
    let done = passed.clone();
    glib::spawn_future_local(async move {
        let view = || Some(readers(&window()?).first()?.first_child()?);
        until("the document", || view().is_some_and(|v| !v.can_focus())).await;
        let window = window().unwrap();
        let frame = readers(&window).remove(0);
        let focus = || {
            let page = view().unwrap();
            let own = (frame.can_focus(), frame.is_focusable(), frame.grab_focus());
            (own, page.can_focus(), page.grab_focus())
        };
        let before = focus();
        // The document is a stop for Tab, and its page is none.
        assert_eq!(before, ((true, true, true), false, false));
        let toggle = widgets(&window)
            .into_iter()
            .find_map(|w| w.downcast::<gtk4::Button>().ok())
            .unwrap();
        toggle.emit_clicked();
        until("the hidden document", || !frame.is_mapped()).await;
        assert!(!frame.grab_focus());
        toggle.emit_clicked();
        until("the document again", || frame.is_mapped()).await;
        assert_eq!(focus(), before);
        done.set(true);
        window.close();
    });
    super::super::super::start::show::<true, ()>(app, plan, Default::default(), false, |_| Ok(()))
        .unwrap();
    assert!(passed.get());
}

fn widget_text(widget: &Widget) -> Option<String> {
    let label = widget.first_child()?.downcast::<Label>().ok()?;
    Some(label.text().into())
}

/// A window with one page, whose worker approves everything.
struct Tab {
    window: Window,
    mount: Mount,
    actions: mpsc::Receiver<Action>,
    loads: Cell<u32>,
    /// The answers that steps of the page wait for.
    answers: RefCell<Vec<oneshot::Sender<bool>>>,
}

impl Tab {
    fn new(app: Rc<App>, address: &str, sandbox: &str) -> Self {
        Self::open(
            app,
            address,
            Page::Web {
                sandbox: sandbox.into(),
                listens: true,
                asks: false,
                waits: false,
            },
        )
    }

    fn open(app: Rc<App>, address: &str, page: Page) -> Self {
        let tab = Self::within(Window::new(), app, address, page);
        tab.mount.root.set_size_request(400, 300);
        tab.window.set_child(Some(&tab.mount.root));
        tab.window.present();
        tab
    }

    /// A page for a window that has more in it.
    fn within(window: Window, app: Rc<App>, address: &str, page: Page) -> Self {
        let (tx, actions) = mpsc::channel();
        let mut mount = Mount::new(tx, app);
        mount.root.set_size_request(400, 60);
        let target = exact_scene::Target::new(1, 1, 1);
        let grant = Grant {
            visit: 1,
            session: 1,
            target,
            resource: 1,
            source: address.into(),
        };
        let (width, pixels) = (400., 400);
        mount.open(grant, Some(page), Size { width, pixels });
        let loads = Cell::new(0);
        Self {
            window,
            mount,
            actions,
            loads,
            answers: RefCell::default(),
        }
    }

    fn loads(&self) -> u32 {
        for action in self.actions.try_iter() {
            match action {
                Action::Approve(_, answer) => drop(answer.send(true)),
                Action::Measured(m) => {
                    let web = self.mount.load.as_ref().unwrap().web();
                    assert_eq!(m.size.is_none(), web);
                    self.loads.set(self.loads.get() + 1);
                }
                _ => {}
            }
        }
        self.loads.get()
    }

    fn view(&self) -> Widget {
        self.mount.root.first_child().unwrap()
    }

    fn address(&self) -> String {
        let webkit = self.mount.app.webkit().unwrap();
        webkit.address(&self.view()).unwrap_or_default()
    }

    async fn run(&self, script: &'static str) -> Option<f64> {
        let webkit = self.mount.app.webkit().unwrap();
        webkit.evaluate(&self.view(), script, Some("test")).await
    }
}

type Asked = Arc<Mutex<Vec<(String, String)>>>;

/// Serve one page at every path and note each path with the head of its request.
fn server() -> (String, Asked) {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let home = format!("http://{}", listener.local_addr().unwrap());
    let asked = Asked::default();
    let (seen, port) = (asked.clone(), listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        // WebKit also opens connections that it may use later.
        for stream in listener.incoming() {
            let seen = seen.clone();
            std::thread::spawn(move || answer(stream.unwrap(), port, &seen));
        }
    });
    (home, asked)
}

fn answer(mut stream: std::net::TcpStream, port: u16, seen: &Asked) {
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        if stream.read(&mut byte).unwrap_or(0) == 0 {
            return;
        }
        head.push(byte[0]);
    }
    let head = String::from_utf8_lossy(&head).into_owned();
    let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
    let inner = match path.as_str() {
        "/again" => format!("http://localhost:{port}/inner"),
        _ => "about:blank".into(),
    };
    // Frames of the site, or of another one, ask while the page goes elsewhere.
    let (goes, frame) = match path.as_str() {
        "/race" => (format!("http://localhost:{port}/raced"), "/inner".into()),
        "/crowd" => ("/calm".into(), format!("http://localhost:{port}/inner")),
        _ => Default::default(),
    };
    // The page then starts again, since a step gets out only now and then.
    let race = r#"<script>let n = 0;
    const add = () => document.body.append(Object.assign(document.createElement("iframe"), { src: "FRAME?" + ++n, hidden: true }));
    const timer = "GOES" && setInterval(() => {
        if (n >= 50) { clearInterval(timer); setTimeout(() => location.reload(), 150); return; }
        location = n == 20 ? "/go" : "GOES";
        for (let i = 0; i < 10; i++) setTimeout(add);
    }, 10)</script>"#;
    let windows = r#"<body style="margin:0"><style>a,form,button{display:block;height:50px;margin:0}</style><a href="/linked" target="_blank">Link</a><button onclick="window.open('/scripted')">Open</button><form action="/search" target="_blank"><button name="q" value="tea">Search</button></form><form action="/mailed" method="post" target="_blank"><button>Mail</button></form><form action="/order" method="post"><button>Order</button></form><a href="/next">Next</a><script>window.open("/unasked")</script>"#;
    let next = if path == "/calm" { "/go" } else { "/next" };
    let race = race.replace("GOES", &goes).replace("FRAME", &frame);
    let body = format!(
        r#"<body style="margin:0"><style>a{{display:block;height:100px}}</style><a href="http://localhost:{port}/other">Out</a><a href="{next}">Next</a><a href="file:///etc/hostname">File</a><script>document.body.dataset.ran = 1; if (location.pathname == "/leave") location = "http://localhost:{port}/left"</script><button style="display:block;height:100px" onclick="location = 'http://localhost:{port}/left'">Leave</button><iframe hidden src="{inner}"></iframe>{race}"#
    );
    let body = match path.as_str() {
        "/windows" => windows.into(),
        _ => body,
    };
    if path == "/go" {
        let _ = write!(stream, "HTTP/1.1 302 Found\r\nLocation: http://localhost:{port}/raced\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    let status = match path.as_str() {
        "/missing" => "404 Not Found",
        _ => "200 OK",
    };
    let slow = path == "/slow";
    if path == "/late" {
        std::thread::sleep(Duration::from_millis(500));
    }
    seen.lock().unwrap().push((path, head));
    if slow {
        // Keep the page waiting until it goes away.
        let _ = stream.read(&mut [0]);
        return;
    }
    let length = body.len();
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html\r\nSet-Cookie: seen=1; Max-Age=600\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n{body}"
    );
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool and WebKitGTK 6"]
fn seeded_a_web_page_stays_at_its_address_and_in_its_sandbox() {
    const RAN: &str = "Number(document.body.dataset.ran || 0)";
    let (home, asked) = server();
    let folder = tempfile::tempdir().unwrap();
    let opened = Rc::new(RefCell::new(Vec::new()));
    let app = |folder: PathBuf| {
        let list = opened.clone();
        Rc::new(App {
            browse: Box::new(move |address| list.borrow_mut().push(address.to_owned())),
            ..App::new(Some(folder))
        })
    };
    let shared = app(folder.path().into());
    glib::MainContext::default().block_on(async {
        let first = Tab::new(shared.clone(), &format!("{home}/first"), "");
        until("the first page", || first.loads() == 1).await;
        assert_eq!(first.run(RAN).await, Some(0.), "a script ran");

        let press = async |tab: &Tab, y: f32| {
            input(&tab.window, Some((&tab.view(), 20., y)), &["click", "1"]).await;
        };
        press(&first, 150.).await;
        until("a link inside the site", || first.loads() == 2).await;
        assert_eq!(first.address(), format!("{home}/next"));
        press(&first, 50.).await;
        until("a link that leaves", || !opened.borrow().is_empty()).await;
        assert!(opened.borrow()[0].ends_with("/other"), "{opened:?}");
        press(&first, 250.).await;
        glib::timeout_future(Duration::from_millis(500)).await;
        assert_eq!(first.address(), format!("{home}/next"));
        assert_eq!((first.loads(), opened.borrow().len()), (2, 1));
        first.window.destroy();

        // A script cannot leave the site, and opens nothing without a press.
        let leaves = Tab::new(shared.clone(), &format!("{home}/leave"), "allow-scripts");
        until("a page with scripts", || leaves.loads() == 1).await;
        glib::timeout_future(Duration::from_millis(500)).await;
        assert_eq!(leaves.run(RAN).await, Some(1.));
        press(&leaves, 350.).await;
        glib::timeout_future(Duration::from_millis(500)).await;
        assert_eq!(leaves.address(), format!("{home}/leave"));
        assert_eq!(opened.borrow().len(), 1);
        press(&leaves, 50.).await;
        until("a link from a page with scripts", || {
            opened.borrow().len() == 2
        })
        .await;
        let went = |path: &str| asked.lock().unwrap().iter().any(|(at, _)| at == path);
        assert!(!went("/left"), "the other site had a request");
        leaves.window.destroy();

        let races = Tab::new(shared.clone(), &format!("{home}/race"), "allow-scripts");
        until("a page that starts again", || {
            races.loads();
            let asked = asked.lock().unwrap();
            asked.iter().filter(|(at, _)| at == "/race").count() > 8
                || asked.iter().any(|(at, _)| at == "/raced")
        })
        .await;
        assert!(!went("/raced"), "the other site had a request");
        assert_eq!(races.address(), format!("{home}/race"));
        races.window.destroy();
        let crowd = Tab::new(shared.clone(), &format!("{home}/crowd"), "allow-scripts");
        until("a step inside the site", || {
            crowd.loads() > 0 && crowd.address() == format!("{home}/calm")
        })
        .await;
        // The server sends this link on to the other site.
        press(&crowd, 150.).await;
        until("a link that is sent on", || opened.borrow().len() == 3).await;
        assert!(opened.borrow()[2].ends_with("/raced"), "{opened:?}");
        assert!(!went("/raced"), "the other site had a request");
        crowd.window.destroy();

        let mut again = Tab::new(shared.clone(), &format!("{home}/again"), "allow-scripts");
        for (loads, whole) in [(1, false), (2, true)] {
            until("a page to load again", || again.loads() == loads).await;
            again.mount.ask(Ask::Reload { whole });
        }
        until("the last load", || again.loads() == 3).await;
        let heads = asked.lock().unwrap().clone();
        let heads = heads.iter().filter(|(path, _)| path == "/again");
        let past_caches = heads.map(|(_, head)| head.contains("Cache-Control: no-cache"));
        assert_eq!(past_caches.collect::<Vec<_>>(), [false, false, true]);
        assert!(went("/inner"), "a frame of a page shows another site");
        again.window.destroy();

        // A link of a document opens in the browser too, unless the app takes it.
        const MORE: &str = "https://example.invalid/more";
        let link = |links| Page::Document {
            html: format!(r#"<a href="{MORE}" style="display:block">More</a>"#).into(),
            scripts: false,
            links,
            all: false,
        };
        let mail = Tab::open(shared.clone(), "/mail.html", link(true));
        until("a document of the app", || mail.loads() == 1).await;
        press(&mail, 15.).await;
        let mut trail = Vec::new();
        until("a link for the app", || {
            told(&mail, &mut trail);
            !trail.is_empty()
        })
        .await;
        assert_eq!(trail, [format!("navigate about:blank  {MORE}")]);
        assert_eq!(opened.borrow().len(), 3);
        mail.window.destroy();
        let mail = Tab::open(shared.clone(), "/mail.html", link(false));
        until("a document", || mail.loads() == 1).await;
        press(&mail, 15.).await;
        until("a link of a document", || opened.borrow().len() == 4).await;
        assert_eq!(opened.borrow()[3], MORE);
        mail.window.destroy();

        // Only `allow-same-origin` keeps a cookie for the next start of the app.
        for (path, sandbox, start, kept) in [
            ("/a", "", 1, false),
            ("/b", "", 2, false),
            ("/c", "allow-same-origin", 3, false),
            ("/d", "allow-same-origin", 3, true),
        ] {
            let folder = folder.path().join(format!("{start}"));
            let tab = Tab::new(app(folder.clone()), &format!("{home}{path}"), sandbox);
            until(path, || tab.loads() == 1).await;
            glib::timeout_future(Duration::from_millis(1500)).await;
            let list = asked.lock().unwrap().clone();
            let sent = list.iter().find(|(at, _)| at == path);
            let sent = sent.map(|(_, head)| head.contains("seen=1"));
            assert_eq!(sent, Some(kept), "{path}: {list:?}");
            assert_eq!(folder.exists(), !sandbox.is_empty());
            tab.window.destroy();
        }
    });
}

/// What a page has told the app since the last call. Of changes in a row only the last counts.
fn told(tab: &Tab, trail: &mut Vec<String>) {
    for action in tab.actions.try_iter() {
        let line = match action {
            Action::Approve(_, answer) => {
                let _ = answer.send(true);
                continue;
            }
            Action::Measured(_) => "load".to_owned(),
            Action::Message(message) => {
                let Said::Moved(told) = message.said else {
                    continue;
                };
                let (told, answer) = told.lock().unwrap().take().unwrap();
                tab.answers.borrow_mut().extend(answer);
                let ways = [(told.back, "<"), (told.forward, ">"), (told.loading, "~")];
                let ways = ways.map(|(on, sign)| if on { sign } else { "" }).concat();
                let more = [&told.destination, told.error].concat();
                let (event, url) = (told.event.name(), &told.url);
                format!("{event} {url} {ways} {more}").trim_end().to_owned()
            }
            _ => continue,
        };
        let change = |line: &String| line.starts_with("currententrychange");
        if change(&line) && trail.last().is_some_and(change) {
            trail.pop();
        }
        trail.push(line);
    }
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool and WebKitGTK 6"]
fn seeded_an_app_moves_a_web_page_and_hears_where_it_goes() {
    let (home, asked) = server();
    let away = home.replace("127.0.0.1", "localhost");
    let opened = Rc::new(RefCell::new(Vec::new()));
    let list = opened.clone();
    let app = Rc::new(App {
        browse: Box::new(move |address| list.borrow_mut().push(address.to_owned())),
        ..App::new(None)
    });
    let times = |path: &str| {
        let asked = asked.lock().unwrap();
        asked.iter().filter(|(at, _)| at == path).count()
    };
    let went = |path: &str| times(path) > 0;
    glib::MainContext::default().block_on(async {
        let mut tab = Tab::new(app.clone(), &format!("{home}/first"), "allow-scripts");
        let trail = RefCell::new(Vec::new());
        // The events up to the one that ends a step.
        let hears = async |tab: &Tab, expected: &[&str]| {
            let start = Instant::now();
            loop {
                told(tab, &mut trail.borrow_mut());
                let ends = |line: &String| {
                    line.starts_with("navigatesuccess") || line.starts_with("navigateerror")
                };
                if trail.borrow().last().is_some_and(ends) {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(10), "{trail:?}");
                glib::timeout_future(Duration::from_millis(20)).await;
            }
            // Nothing follows the end.
            glib::timeout_future(Duration::from_millis(200)).await;
            told(tab, &mut trail.borrow_mut());
            let heard = trail.take().into_iter();
            let heard = heard.map(|line| line.replace(&home, "HOME").replace(&away, "AWAY"));
            assert_eq!(heard.collect::<Vec<_>>(), expected);
        };
        let arrives = |at: &str, ways: &str| {
            [
                format!("currententrychange {at} {ways}~"),
                "load".into(),
                format!("navigatesuccess {at} {ways}").trim_end().to_owned(),
            ]
        };
        macro_rules! arrives {
            ($at:expr, $ways:expr) => {
                let lines = arrives($at, $ways);
                hears(&tab, &lines.each_ref().map(String::as_str)).await;
            };
        }
        let fails =
            |at: &str, ways: &str, error: &str| format!("navigateerror {at} {ways} {error}");

        arrives!("HOME/first", "");
        tab.mount.ask(Ask::Navigate(format!("{away}/second")));
        arrives!("AWAY/second", "<");
        tab.mount.ask(Ask::Traverse(-1));
        arrives!("HOME/first", ">");
        assert_eq!(tab.address(), format!("{home}/first"));
        // The page from the history is bound to its own site again.
        let press = async |tab: &Tab, y: f32| {
            input(&tab.window, Some((&tab.view(), 20., y)), &["click", "1"]).await;
        };
        press(&tab, 50.).await;
        until("a link out of the page from the history", || {
            !opened.borrow().is_empty()
        })
        .await;
        assert_eq!(opened.take(), [format!("{away}/other")]);

        // What cannot be reached leaves the page and its history as they are.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let closed = format!("http://{}/", port.local_addr().unwrap());
        drop(port);
        for (ask, error) in [
            (Ask::Refused, "NotSupportedError"),
            (Ask::Traverse(-1), "InvalidStateError"),
            (Ask::Navigate(closed), "NetworkError"),
        ] {
            tab.mount.ask(ask);
            hears(&tab, &[&fails("HOME/first", ">", error)]).await;
            assert_eq!(tab.address(), format!("{home}/first"));
        }
        tab.mount.ask(Ask::Navigate(format!("{away}/slow")));
        until("a slow page", || went("/slow")).await;
        tab.mount.ask(Ask::Stop);
        hears(&tab, &[&fails("HOME/first", ">", "AbortError")]).await;
        // Stopped before it starts.
        tab.mount.ask(Ask::Navigate(format!("{away}/never")));
        tab.mount.ask(Ask::Stop);
        hears(&tab, &[&fails("HOME/first", ">", "AbortError")]).await;
        assert_eq!(tab.address(), format!("{home}/first"));
        // Another one takes the place of a page that has started, which then has no end.
        tab.mount.ask(Ask::Navigate(format!("{away}/slow")));
        until("a second slow page", || times("/slow") == 2).await;
        tab.mount.ask(Ask::Traverse(1));
        arrives!("AWAY/second", "<");
        // The page can go back too, and is then bound to the site that it left before.
        tab.run("history.back(), 1").await;
        arrives!("HOME/first", ">");

        // The page is still bound to its site, and only a link inside it is one to follow.
        press(&tab, 50.).await;
        until("a link that leaves", || !opened.borrow().is_empty()).await;
        assert_eq!(opened.take(), [format!("{away}/other")]);
        press(&tab, 150.).await;
        let mut lines = vec![format!("navigate HOME/first > {home}/next").replace(&home, "HOME")];
        lines.extend(arrives("HOME/next", "<"));
        hears(&tab, &Vec::from_iter(lines.iter().map(String::as_str))).await;

        // A server can send the page on, and the page then stays there.
        tab.mount.ask(Ask::Navigate(format!("{home}/go")));
        arrives!("AWAY/raced", "<");
        tab.mount.ask(Ask::Navigate(format!("{home}/leave")));
        arrives!("HOME/leave", "<");
        assert!(!went("/left"), "the other site had a request");
        tab.mount.ask(Ask::Navigate(format!("{home}/leave#end")));
        until("a place in the page", || {
            told(&tab, &mut trail.borrow_mut());
            tab.address().ends_with("#end") && !trail.borrow().is_empty()
        })
        .await;
        let place = format!("currententrychange {home}/leave#end <");
        assert_eq!(trail.take(), [place]);

        // The page gets nowhere while one from another site is on its way for the app.
        const LEAVE: &str = "setInterval(() => document.links[0].click(), 20)";
        tab.run(LEAVE).await;
        tab.mount.ask(Ask::Navigate(format!("{away}/late")));
        arrives!("AWAY/late", "<");
        assert!(!went("/other"), "the other site had a request");
        // Its own link takes the place of one from the same site, and it can go on from there.
        tab.mount.ask(Ask::Navigate(format!("{away}/slow")));
        until("a third slow page", || times("/slow") == 3).await;
        tab.run("document.links[1].click(), 1").await;
        until("the link", || {
            told(&tab, &mut trail.borrow_mut());
            let last = trail.borrow().last().cloned();
            last.is_some_and(|line| line.starts_with("navigatesuccess"))
        })
        .await;
        let mut lines = vec![
            fails("AWAY/late", "<", "AbortError"),
            "navigate AWAY/late < AWAY/next".into(),
        ];
        lines.extend(arrives("AWAY/next", "<"));
        hears(&tab, &Vec::from_iter(lines.iter().map(String::as_str))).await;
        tab.mount.ask(Ask::Navigate(format!("{home}/missing")));
        let missing = "currententrychange HOME/missing <~";
        hears(
            &tab,
            &[missing, &fails("HOME/missing", "<", "NetworkError")],
        )
        .await;
        tab.mount.ask(Ask::Navigate("about:blank".into()));
        arrives!("about:blank", "<");

        // The history ends with the page, and the app can start another one.
        terminate(&tab);
        hears(&tab, &[&fails("about:blank", "", "crashed")]).await;
        tab.mount.ask(Ask::Traverse(-1));
        hears(&tab, &[&fails("about:blank", "", "InvalidStateError")]).await;
        tab.mount.ask(Ask::Navigate(format!("{away}/second")));
        arrives!("AWAY/second", "");
        tab.window.destroy();
    });
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool and WebKitGTK 6"]
fn seeded_a_document_hears_a_text_with_every_character() {
    let page = Page::Document {
        html: DECK.into(),
        scripts: true,
        links: false,
        all: false,
    };
    let mut tab = Tab::open(Default::default(), "/deck.html", page);
    tab.mount.ask(Ask::Post("a\0é".into()));
    let mut heard = None;
    glib::MainContext::default().block_on(until("the text", || {
        for action in tab.actions.try_iter() {
            match action {
                Action::Approve(_, answer) => drop(answer.send(true)),
                Action::Message(message) => match message.said {
                    Said::Text(text) => heard = text,
                    Said::Moved(_) => {}
                },
                _ => {}
            }
        }
        heard.is_some()
    }));
    assert_eq!(heard.as_deref(), Some("heard a\0é"));
    tab.window.destroy();
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool and WebKitGTK 6"]
fn seeded_the_keyboard_opens_the_links_of_a_document_without_scripts() {
    const LINKS: &str = r#"<p><a href="https://example.invalid/NAME/1">One</a> <a href="https://example.invalid/NAME/2">Two</a>"#;
    let opened = Rc::new(RefCell::new(Vec::new()));
    let list = opened.clone();
    let app = Rc::new(App {
        browse: Box::new(move |address| list.borrow_mut().push(address.to_owned())),
        ..App::new(None)
    });
    let fixed = gtk4::Fixed::new();
    let window = Window::builder().child(&fixed).build();
    let button = |y| {
        let button = gtk4::Button::with_label("App");
        fixed.put(&button, 0., y);
        button
    };
    let before = button(0.);
    let documents = [("a", LINKS), ("b", LINKS), ("text", "Nothing to press")];
    let mut y = 0.;
    let tabs = documents.map(|(name, html)| {
        y += 100.;
        let page = Page::Document {
            html: html.replace("NAME", name).into(),
            scripts: false,
            links: false,
            all: false,
        };
        let tab = Tab::within(window.clone(), app.clone(), name, page);
        fixed.put(&tab.mount.root, 0., y);
        tab
    });
    let list = gtk4::ScrolledWindow::builder().height_request(20).build();
    fixed.put(&list, 0., 270.);
    let after = button(400.);
    let page = Page::Document {
        html: r#"<body data-keys="" onkeydown="this.dataset.keys += event.key">Type"#.into(),
        scripts: true,
        links: false,
        all: false,
    };
    let typed = Tab::within(window.clone(), app.clone(), "typed", page);
    fixed.put(&typed.mount.root, 0., 500.);
    window.present();
    let [a, b, text] = &tabs;
    glib::MainContext::default().block_on(async {
        until("the documents", || {
            let loaded = tabs.iter().filter(|tab| tab.loads() == 1).count() == 3;
            loaded && typed.loads() == 1 && a.view().can_focus() && b.view().can_focus()
        })
        .await;
        let key = async |key: &str| {
            input(&window, None, &["key", key]).await;
        };
        // Enter on the link that has the focus opens the address it leads to.
        let opens = async |address: &str| {
            let count = opened.borrow().len();
            key("Return").await;
            until(address, || opened.borrow().len() > count).await;
            let last = opened.borrow().last().cloned().unwrap();
            assert_eq!(last, format!("https://example.invalid/{address}"));
        };
        // A page moves the focus after the key has reached it.
        let reaches = async |address: &str| {
            let page = if address.starts_with('a') { a } else { b };
            until(address, || page.view().has_focus()).await;
            let active = match address.ends_with('1') {
                true => "Number(document.activeElement.textContent == 'One')",
                false => "Number(document.activeElement.textContent == 'Two')",
            };
            settles(page, active).await;
            opens(address).await;
        };
        before.grab_focus();
        for address in ["a/1", "a/2", "b/1", "b/2"] {
            key("Tab").await;
            reaches(address).await;
        }
        key("Tab").await;
        until("the list after a document", || list.has_focus()).await;
        key("Tab").await;
        until("the document without a link", || {
            text.mount.root.has_focus()
        })
        .await;
        key("Tab").await;
        until("the end of the documents", || after.has_focus()).await;
        key("shift+Tab").await;
        until("the last document", || text.mount.root.has_focus()).await;
        key("shift+Tab").await;
        until("the list before it", || list.has_focus()).await;
        for address in ["b/2", "b/1", "a/2", "a/1"] {
            key("shift+Tab").await;
            reaches(address).await;
        }
        key("shift+Tab").await;
        until("the start of the documents", || before.has_focus()).await;
        // A page can get another key before it has answered a Tab that leaves it.
        for address in ["a/1", "a/2", "b/1"] {
            key("Tab").await;
            reaches(address).await;
        }
        input(&window, None, &["key", "--delay", "0", "shift+Tab", "F8"]).await;
        reaches("a/2").await;
        // WebKit also moves the focus while Alt is down.
        key("Tab").await;
        reaches("b/1").await;
        key("alt+shift+Tab").await;
        reaches("a/2").await;
        key("shift+Tab").await;
        reaches("a/1").await;
        key("shift+Tab").await;
        until("the start again", || before.has_focus()).await;
        // A press on another page moves the focus there. The last Tab stays behind.
        key("Tab").await;
        until("the first document", || a.view().has_focus()).await;
        key("Tab").await;
        settles(a, "Number(document.activeElement.textContent == 'Two')").await;
        input(&window, Some((&typed.view(), 1., 1.)), &["click", "1"]).await;
        until("the pressed page", || typed.view().has_focus()).await;
        key("x").await;
        settles(&typed, "Number(document.body.dataset.keys.endsWith('x'))").await;
        assert_eq!(
            typed.run("document.body.dataset.keys.length").await,
            Some(1.)
        );
    });
    window.destroy();
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool and WebKitGTK 6"]
fn seeded_a_web_page_sends_forms_and_opens_windows_only_when_its_sandbox_says_so() {
    let (home, asked) = server();
    let opened = Rc::new(RefCell::new(Vec::new()));
    let list = opened.clone();
    let app = Rc::new(App {
        browse: Box::new(move |address| list.borrow_mut().push(address.to_owned())),
        ..App::new(None)
    });
    let address = format!("{home}/windows");
    glib::MainContext::default().block_on(async {
        // The rows of the page, from the top.
        let rows = [0, 1, 2, 3, 4, 5].map(|row| row as f32 * 50. + 25.);
        let [link, script, search, mail, order, next] = rows;
        let press = async |tab: &Tab, y: f32| {
            input(&tab.window, Some((&tab.view(), 20., y)), &["click", "1"]).await;
        };
        let shut = Tab::new(app.clone(), &address, "allow-scripts");
        until("the page", || shut.loads() == 1).await;
        for y in rows {
            press(&shut, y).await;
        }
        until("the last press", || {
            shut.address() == format!("{home}/next")
        })
        .await;
        assert_eq!(*opened.borrow(), [""; 0]);
        shut.window.destroy();

        let open = Tab::new(
            app.clone(),
            &address,
            "allow-scripts allow-forms allow-popups",
        );
        until("the page with more", || open.loads() == 1).await;
        for (y, path) in [
            (link, "/linked"),
            (script, "/scripted"),
            (search, "/search?q=tea"),
        ] {
            press(&open, y).await;
            until(path, || !opened.borrow().is_empty()).await;
            assert_eq!(opened.take(), [format!("{home}{path}")]);
        }
        // An address would leave out what this form posts.
        press(&open, mail).await;
        press(&open, order).await;
        until("a form", || open.address() == format!("{home}/order")).await;
        open.window.destroy();
        let heads = asked.lock().unwrap().clone();
        let sent = heads.iter().filter(|(path, _)| path == "/order");
        let methods: Vec<_> = sent.map(|(_, head)| head.starts_with("POST ")).collect();
        assert_eq!(methods, [true]);
        assert_eq!(*opened.borrow(), [""; 0]);
    });
}

/// End the process of a page. WebKit reports that as it does a crash.
fn terminate(tab: &Tab) {
    unsafe {
        type End = unsafe extern "C" fn(*mut glib::gobject_ffi::GObject);
        let library = libloading::Library::new(tab.mount.app.library).unwrap();
        let end = library.get::<End>(b"webkit_web_view_terminate_web_process\0");
        end.unwrap()(tab.view().upcast_ref::<glib::Object>().as_ptr());
    }
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with WebKitGTK 6"]
fn seeded_a_document_ends_its_messages_once() {
    const PAGE: &str = r#"<script>addEventListener("message", event => {
        if (event.source === null) parent.postMessage("last", "*");
        else if (event.data == "last") { close(); parent.postMessage("late", "*"); }
    }); parent.postMessage("ready", "*")</script>"#;
    let page = Page::Document {
        html: PAGE.into(),
        scripts: true,
        links: false,
        all: false,
    };
    let mut tab = Tab::open(Default::default(), "/deck.html", page);
    let heard = RefCell::new(Vec::new());
    let hear = |tab: &Tab| {
        for action in tab.actions.try_iter() {
            match action {
                Action::Approve(_, answer) => drop(answer.send(true)),
                Action::Message(message) if message.active.upgrade().is_some() => {
                    if let Said::Text(text) = message.said {
                        heard.borrow_mut().push(text.unwrap_or("closed".into()));
                    }
                }
                _ => {}
            }
        }
        heard.borrow().join(" ")
    };
    let refused = |tab: &Tab| tab.view().is::<Label>();
    glib::MainContext::default().block_on(async {
        until("the document", || hear(&tab) == "ready").await;
        tab.mount.ask(Ask::Post("end".into()));
        until("the end", || hear(&tab) == "ready last closed").await;
        // The document stays, and neither side hears the other.
        tab.mount.ask(Ask::Post("end".into()));
        assert_eq!(tab.run("1").await, Some(1.));
        assert_eq!(hear(&tab), "ready last closed");
        terminate(&tab);
        until("the refusal", || refused(&tab)).await;
        assert_eq!(hear(&tab), "ready last closed");

        tab.mount.ask(Ask::Reload { whole: false });
        until("the document again", || {
            hear(&tab) == "ready last closed ready"
        })
        .await;
        terminate(&tab);
        until("the end of the process", || {
            hear(&tab) == "ready last closed ready closed"
        })
        .await;
        assert!(refused(&tab));
    });
    tab.window.destroy();
}

#[gtk4::test]
#[ignore = "requires an isolated display with WebKitGTK 6"]
fn seeded_a_document_is_as_wide_as_its_box_on_a_display_without_a_resolution() {
    gtk4::Settings::default().unwrap().set_gtk_xft_dpi(0);
    let page = Page::Document {
        html: r#"<body style="margin:0"><div style="height:25vw">Wide</div>"#.into(),
        scripts: false,
        links: false,
        all: false,
    };
    let fixed = gtk4::Fixed::new();
    let window = Window::builder().child(&fixed).build();
    let tab = Tab::within(window, Default::default(), "/wide.html", page);
    fixed.put(&tab.mount.root, 0., 0.);
    tab.window.present();
    let mut height = None;
    glib::MainContext::default().block_on(async {
        until("a height", || {
            for action in tab.actions.try_iter() {
                match action {
                    Action::Approve(_, answer) => drop(answer.send(true)),
                    Action::Measured(measured) => height = measured.size,
                    _ => {}
                }
            }
            height.is_some()
        })
        .await;
        assert_eq!(height, Some((400., 100.)));
        assert_eq!(tab.run("innerWidth").await, Some(400.));
    });
    tab.window.destroy();
}

struct Server(std::process::Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// An address on `localhost` that answers with a redirect. The certificate is its own.
fn moved(folder: &std::path::Path, to: &str) -> (String, Server) {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = port.local_addr().unwrap().port().to_string();
    let key = "req -x509 -newkey rsa:2048 -nodes -subj /CN=localhost -keyout key.pem -out cert.pem";
    let log = std::fs::File::create(folder.join("log")).unwrap();
    let openssl = |args: &str| {
        let mut run = Command::new("openssl");
        run.args(args.split(' ')).current_dir(folder);
        run.stdout(Stdio::null()).stderr(log.try_clone().unwrap());
        run
    };
    assert!(openssl(key).status().unwrap().success());
    let answer = format!("HTTP/1.1 302 Found\r\nLocation: {to}\r\nContent-Length: 0\r\n\r\n");
    std::fs::write(folder.join("moved"), answer).unwrap();
    let serve = format!("s_server -accept {port} -key key.pem -cert cert.pem -HTTP");
    let server = Server(openssl(&serve).spawn().unwrap());
    (format!("https://localhost:{port}/moved"), server)
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with openssl and WebKitGTK 6"]
fn seeded_a_secure_page_is_not_sent_on_to_a_plain_address() {
    let (home, asked) = server();
    let folder = tempfile::tempdir().unwrap();
    let (address, _server) = moved(folder.path(), &format!("{home}/plain"));
    let app = Rc::new(App::new(Some(folder.path().join("web"))));
    let webkit = app.webkit().unwrap();
    unsafe {
        // Trust the certificate of the test.
        type Trust = unsafe extern "C" fn(*mut glib::gobject_ffi::GObject, i32);
        let library = libloading::Library::new(app.library).unwrap();
        let trust = library
            .get::<Trust>(b"webkit_network_session_set_tls_errors_policy\0")
            .unwrap();
        trust(app.network(&webkit, true).unwrap().as_ptr(), 0);
    }
    glib::MainContext::default().block_on(async {
        glib::timeout_future(Duration::from_millis(500)).await;
        let tab = Tab::new(app.clone(), &address, "allow-same-origin");
        until("an answer", || {
            tab.loads() > 0 || tab.mount.load.as_ref().unwrap().failed.get()
        })
        .await;
        let log = std::fs::read_to_string(folder.path().join("log")).unwrap();
        assert!(log.contains("FILE:moved"), "no redirect: {log}");
        let went = asked.lock().unwrap().clone();
        assert_eq!((tab.loads(), went.len()), (0, 0), "{went:?}");
        let label = tab.view().downcast::<Label>().unwrap();
        assert_eq!(label.text(), FAILED);
        tab.window.destroy();

        // An address of the app is held to the same, and the page before it stays.
        let mut tab = Tab::new(app.clone(), &format!("{home}/first"), "allow-same-origin");
        until("a plain page", || tab.loads() == 1).await;
        tab.mount.ask(Ask::Navigate(address));
        let mut trail = Vec::new();
        until("the refusal", || {
            told(&tab, &mut trail);
            !trail.is_empty()
        })
        .await;
        let refused = format!("navigateerror {home}/first  NetworkError");
        assert_eq!(trail, [refused]);
        assert_eq!(tab.address(), format!("{home}/first"));
        assert_eq!(asked.lock().unwrap().len(), 1);
        tab.window.destroy();
    });
}

#[test]
#[ignore = "requires a GTK display"]
fn seeded_a_page_without_the_library_names_the_package_and_logs_it_once() {
    if std::env::var_os("EXACT_TEST_NO_WEBKIT").is_some() {
        gtk4::init().unwrap();
        let app = Rc::new(App {
            library: "libexact-missing.so.0",
            ..App::new(None)
        });
        for _ in 0..2 {
            let tab = Tab::new(app.clone(), "https://example.invalid/", "");
            let label = tab.view().downcast::<Label>().unwrap();
            assert_eq!(label.text(), MISSING);
            // Its first line is inside the box.
            let ink = || {
                (0..200)
                    .any(|at| pixel(&tab.window, at as f32, 8.) != pixel(&tab.window, 399., 299.))
            };
            glib::MainContext::default().block_on(until("the text", ink));
        }
        return;
    }
    let name = "desktop::reader::tests::display::seeded_a_page_without_the_library_names_the_package_and_logs_it_once";
    let run = Command::new(std::env::current_exe().unwrap())
        .args([name, "--exact", "--ignored", "--nocapture"])
        .env("EXACT_TEST_NO_WEBKIT", "1")
        .output()
        .unwrap();
    let log = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{log}");
    assert_eq!(log.matches("libwebkitgtk-6.0-4").count(), 1, "{log}");
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool and WebKitGTK 6"]
fn seeded_a_document_reports_its_links_and_stays() {
    const PAGE: &str = r##"<title>Invoice</title><style>body{margin:0}a,form,button{display:block;height:40px;margin:0}</style><meta http-equiv="refresh" content="0;url=HOME/refresh"><a href="HOME/link">Link</a><a href="https://form.invalid/#HOME/window" target="_blank">Window</a><a href="page">Relative</a><a href="mailto:a@example.invalid">Mail</a><form action="HOME/get?list=1"><input name="reply" value="secret" style="float:right;width:100px"><button style="width:200px">Get</button></form><form action="HOME/wrong" method="post" target="_blank"><input type="hidden" name="reply" value="secret"><button formaction="HOME/post">Post</button></form><a href="#note">Note</a><div style="height:900px"></div><a id="note" href="HOME/end">End</a>"##;
    const APP: &str = r#"component App:
  state links = 0
  state link = "none"
  state rest = ""
  state loads = 0
  action follow(e: FrameNavigation):
    preventDefault()
    links = links + 1
    link = `${e.navigationType} ${e.destination} from ${e.url}`
    rest = `${e.title} ${e.canGoBack} ${e.canGoForward} ${e.loading}`
  action loaded:
    loads = loads + 1
  view:
    column width="100%" height="100%":
      text `Pressed ${links} ${link}`
      text `Rest:${rest}`
      text `Loads ${loads}`
      iframe "/mail.html" sandbox="" navigate=follow load=loaded width=400 height=300
"#;
    let (home, asked) = server();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("mail.html"), PAGE.replace("HOME", &home)).unwrap();
    let plan = contract::compile(APP).unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    let bytes = api::encode(&app, &plan).unwrap();
    let (app, plan) = api::decode(&bytes).unwrap();
    let passed = Rc::new(Cell::new(false));
    let done = passed.clone();
    glib::spawn_future_local(async move {
        says("Loads 1").await;
        let window = window().unwrap();
        let [mail] = readers(&window).try_into().unwrap();
        until("the frame", || mail.height() == 300).await;
        let press = async |row: f32| {
            input(
                &window,
                Some((&mail, 15., row * 40. + 10.)),
                &["click", "1"],
            )
            .await;
        };
        press(0.).await;
        says(&format!("Pressed 1 push {home}/link from about:blank")).await;
        press(1.).await;
        says(&format!(
            "Pressed 2 push https://form.invalid/#{home}/window from about:blank"
        ))
        .await;
        // Neither of these is a link to the web.
        press(2.).await;
        press(3.).await;
        // A form reports its own address, or that of its button, without what it would send.
        press(4.).await;
        says(&format!(
            "Pressed 3 form {home}/get?list=1 from about:blank"
        ))
        .await;
        press(5.).await;
        says(&format!("Pressed 4 form {home}/post from about:blank")).await;
        // Enter in a field sends its form.
        let field = Some((&mail, 350., 4. * 40. + 10.));
        input(&window, field, &["click", "1", "key", "Return"]).await;
        says(&format!(
            "Pressed 5 form {home}/get?list=1 from about:blank"
        ))
        .await;
        // The same link still works, so the document has stayed. The report comes after any of
        // the presses before it.
        press(0.).await;
        says(&format!("Pressed 6 push {home}/link from about:blank")).await;
        // A place in the document is no other page. Its last link then takes the place of this one.
        press(6.5).await;
        glib::timeout_future(Duration::from_millis(500)).await;
        press(6.5).await;
        says(&format!("Pressed 7 push {home}/end from about:blank")).await;
        assert_eq!(text("Rest").as_deref(), Some("Rest: false false false"));
        assert_eq!(text("Loads").as_deref(), Some("Loads 1"));
        assert!(asked.lock().unwrap().is_empty(), "the server had a request");
        done.set(true);
        window.close();
    });
    super::super::super::start::show::<false, ()>(app, plan, Default::default(), false, |_| Ok(()))
        .unwrap();
    assert!(passed.get());
}

#[gtk4::test]
#[ignore = "requires an isolated X11 display with xdotool and WebKitGTK 6"]
fn seeded_a_document_with_scripts_reports_only_what_the_person_presses() {
    // The scripts try each way out by themselves, before and after the host measures the document.
    const PAGE: &str = r##"<style>body{margin:0}a,form,button{display:block;height:40px;margin:0}</style><meta http-equiv="refresh" content="0;url=HOME/refresh"><a href="HOME/link">Link</a><a href="HOME/window" target="_blank">Window</a><form action="HOME/form"><button>Send</button></form><button onclick="document.links[0].click()">Script</button><button onclick="window.open('HOME/open'); location = 'HOME/location'">Away</button><form action="HOME/kept"><button>Keep</button></form><a href="#note">Note</a><div style="height:900px"></div><a id="note" href="HOME/end">End</a><script>
let tries = 0;
document.addEventListener("submit", event => {
  if (event.target === document.forms[0]) event.stopImmediatePropagation();
  else {
    new FormData(event.target);
    event.preventDefault();
  }
});
addEventListener("scroll", () => parent.postMessage("scrolled", "*"));
const leave = () => {
  document.links[0].click();
  document.links[1].click();
  document.forms[0].submit();
  document.forms[0].requestSubmit();
  window.open("HOME/open");
  location = "HOME/location";
  if (++tries < 10) setTimeout(leave, 100); else parent.postMessage("tried", "*");
};
leave();
</script>"##;
    // Without a `message` handler.
    const NOTES: &str = r#"<style>body{margin:0}a{display:block;height:40px}</style><a href="HOME/notes">Notes</a><script>document.links[0].click()</script>"#;
    const APP: &str = r#"component App:
  state links = 0
  state link = "none"
  state said = "nothing"
  state loads = 0
  action follow(e: FrameNavigation):
    links = links + 1
    link = `${e.navigationType} ${e.destination} from ${e.url}`
  action heard(text: string):
    said = text
  action loaded:
    loads = loads + 1
  view:
    column width="100%" height="100%":
      text `Pressed ${links} ${link}`
      text `Said ${said}`
      text `Loads ${loads}`
      iframe "/chapter.html" sandbox="allow-scripts" message=heard navigate=follow load=loaded width=400 height=300
      iframe "/notes.html" sandbox="allow-scripts" navigate=follow width=400 height=40
"#;
    let (home, asked) = server();
    let root = tempfile::tempdir().unwrap();
    for (name, page) in [("chapter.html", PAGE), ("notes.html", NOTES)] {
        std::fs::write(root.path().join(name), page.replace("HOME", &home)).unwrap();
    }
    let plan = contract::compile(APP).unwrap();
    let app = api::describe(root.path(), &plan, false).unwrap();
    let bytes = api::encode(&app, &plan).unwrap();
    let (app, plan) = api::decode(&bytes).unwrap();
    let passed = Rc::new(Cell::new(false));
    let done = passed.clone();
    glib::spawn_future_local(async move {
        says("Loads 1").await;
        says("Said tried").await;
        assert_eq!(text("Pressed").as_deref(), Some("Pressed 0 none"));
        let window = window().unwrap();
        let [chapter, notes] = readers(&window).try_into().unwrap();
        until("the frame", || chapter.height() == 300).await;
        until("the notes", || notes.height() == 40).await;
        let press_in = async |frame: &Widget, row: f32| {
            let place = Some((frame, 15., row * 40. + 10.));
            input(&window, place, &["click", "1"]).await;
        };
        let press = async |row| press_in(&chapter, row).await;
        press(0.).await;
        says(&format!("Pressed 1 push {home}/link from about:blank")).await;
        press(1.).await;
        says(&format!("Pressed 2 push {home}/window from about:blank")).await;
        press(2.).await;
        says(&format!("Pressed 3 form {home}/form from about:blank")).await;
        // A form that the page keeps reports nothing, nor does a script that answers a press
        // without a link. It can press a link then.
        press(5.).await;
        press(4.).await;
        press(3.).await;
        says(&format!("Pressed 4 push {home}/link from about:blank")).await;
        // A place scrolls, and the last link takes the place of this one.
        press(6.5).await;
        says("Said scrolled").await;
        press(6.5).await;
        says(&format!("Pressed 5 push {home}/end from about:blank")).await;
        press_in(&notes, 0.).await;
        says(&format!("Pressed 6 push {home}/notes from about:blank")).await;
        assert_eq!(text("Loads").as_deref(), Some("Loads 1"));
        assert!(asked.lock().unwrap().is_empty(), "the server had a request");
        done.set(true);
        window.close();
    });
    super::super::super::start::show::<false, ()>(app, plan, Default::default(), false, |_| Ok(()))
        .unwrap();
    assert!(passed.get());
}

#[path = "tabs_tests.rs"]
mod tabs;
