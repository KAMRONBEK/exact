use super::*;
use crate::Host;
use std::collections::{BTreeMap, VecDeque};
use std::io::Write;
use std::net::TcpListener;

const PAGE: &str = r#"component App:
  mutation model as shape LoadedModel
  mutation other as shape bool
  action load(url: string):
    send model = loadModel("world", "stage", url)
  action clear:
    send model = unloadModel("world", "stage")
  action attic:
    send other = loadModel("world", "attic", "https://example.org/still")
  action again:
    send other = loadModel("world", "stage", "https://example.org/missing")
  action cellar:
    send other = loadModel("world", "cellar", "https://example.org/still")
  view:
    canvas surface=world() width="100%" height="100%":
      column:
        button "Load" testId="load" press=load("https://example.org/moving")
        button "Still" testId="still" press=load("https://example.org/still")
        button "Missing" testId="missing" press=load("https://example.org/missing")
        button "Damaged" testId="damaged" press=load("https://example.org/damaged")
        button "Stalled" testId="stalled" press=load("https://example.org/stalled")
        button "Plain" testId="plain" press=load("http://example.org/moving")
        button "Attic" testId="attic" press=attic
        button "Again" testId="again" press=again
        button "Cellar" testId="cellar" press=cellar
        button "Clear" testId="clear" press=clear
        text (pending(model) ? "pending" : match failure(model) { case some(why) => why.message, case none => (model?.shown ?? false) ? "shown" : "empty" }) testId="state"
        text match failure(other) { case some(why) => why.message, case none => (other ?? false) ? "shown" : "empty" } testId="other"
        for clip in (model?.clips ?? []) key=clip.name:
          text `${clip.name} ${clip.duration}` testId="clip"
"#;

/// A game that shows a request in the next frame, as the preview does for a small model.
#[derive(Default)]
struct Game {
    /// Whether the models it has still need frames, as the preview does for large pictures.
    uploading: bool,
    shown: BTreeMap<String, Vec<u8>>,
    asked: Vec<(u64, String, Option<Vec<u8>>)>,
    answers: VecDeque<(u64, Result<Shown, String>)>,
}

impl Places for Game {
    fn change(
        &mut self,
        id: u64,
        _: Canvas,
        place: &str,
        bundle: Option<Vec<u8>>,
    ) -> Result<(), String> {
        self.asked.push((id, place.into(), bundle));
        assert_eq!(self.asked.len(), 1, "one request for each frame");
        Ok(())
    }

    fn answer(&mut self) -> Result<Option<(u64, Result<Shown, String>)>, String> {
        Ok(self.answers.pop_front())
    }
}

impl Game {
    fn draw(&mut self) {
        if self.uploading {
            return;
        }
        for (id, place, bundle) in self.asked.drain(..) {
            let answer = match bundle {
                None => {
                    self.shown.remove(&place);
                    Ok(None)
                }
                Some(bytes) if bytes == b"damaged" => Err("the model is damaged".into()),
                Some(bytes) => {
                    let moves = bytes == b"moving";
                    self.shown.insert(place, bytes);
                    let clips = moves.then(|| ("Walk".to_owned(), 0.5));
                    Ok(Some(clips.into_iter().collect()))
                }
            };
            self.answers.push_back((id, answer));
        }
    }
}

fn source(url: &str, stop: &AtomicBool) -> Result<Vec<u8>, String> {
    let name = url.rsplit('/').next().unwrap();
    while name == "stalled" && !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(1));
    }
    match name {
        "stalled" => Err("stopped".into()),
        "missing" => Err("The server did not return a model (HTTP 404).".into()),
        _ => Ok(name.into()),
    }
}

struct Window {
    host: Host,
    models: ModelRequests,
    game: Game,
}

impl Window {
    fn open() -> Self {
        let plan = contract::compile(PAGE).unwrap();
        let links = exact_linux_api::desktop_links();
        let mut host: Host = Host::boot_product(plan, "/", (), (), (540, 840), links).unwrap();
        host.frame().unwrap();
        let models = ModelRequests {
            fetch: source,
            ..Default::default()
        };
        Self {
            host,
            models,
            game: Game::default(),
        }
    }

    fn press(&mut self, id: &str) {
        self.host.press(self.host.find(id).unwrap()).unwrap();
        self.frame();
    }

    fn frame(&mut self) {
        let host = &mut self.host;
        self.models.before_frame(host, &mut self.game).unwrap();
        self.game.draw();
        self.models.after_frame(host, &mut self.game).unwrap();
        self.host.settle().unwrap();
        self.host.frame().unwrap();
    }

    fn text(&self, id: &str) -> String {
        self.host.text(id).unwrap_or_default()
    }

    /// Draw until the request of `id` has its answer.
    #[track_caller]
    fn until(&mut self, id: &str, expected: &str) {
        for _ in 0..2_000 {
            if self.text(id) == expected {
                return;
            }
            self.frame();
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("{id} is {:?} and not {expected:?}", self.text(id));
    }
}

#[test]
fn a_page_loads_replaces_and_clears_the_model_of_its_game() {
    let mut window = Window::open();
    window.press("load");
    window.until("state", "shown");
    assert_eq!(window.text("clip"), "Walk 0.5");
    assert_eq!(window.game.shown["stage"], b"moving");
    window.press("still");
    window.until("state", "shown");
    assert_eq!(window.game.shown["stage"], b"still");
    assert_eq!(window.text("clip"), "");
    window.press("clear");
    window.until("state", "empty");
    assert!(window.game.shown.is_empty());
}

#[test]
fn a_model_that_fails_leaves_the_last_one_and_says_why() {
    let mut window = Window::open();
    window.press("load");
    window.until("state", "shown");
    for (id, why) in [
        ("missing", "The server did not return a model (HTTP 404)."),
        ("damaged", "the model is damaged"),
        ("plain", "Use an HTTPS address for the model."),
    ] {
        window.press(id);
        window.until("state", why);
        assert_eq!(window.game.shown["stage"], b"moving", "{id}");
    }
}

#[test]
fn a_later_request_for_a_place_ends_the_earlier_one() {
    let mut window = Window::open();
    window.press("stalled");
    assert_eq!(window.text("state"), "pending");
    let stop = window.models.active[0]._stop.0.clone();
    window.press("load");
    assert!(stop.load(Ordering::Relaxed));
    window.until("state", "shown");
    assert_eq!(window.game.shown["stage"], b"moving");
    // A clear ends a download too, and nothing of it is shown later.
    window.press("stalled");
    window.press("clear");
    window.until("state", "empty");
    assert!(window.game.shown.is_empty() && window.models.active.is_empty());
}

#[test]
fn a_model_that_the_game_has_gets_the_answer_of_the_game() {
    let mut window = Window::open();
    window.game.uploading = true;
    window.press("load");
    for _ in 0..2_000 {
        if !window.game.asked.is_empty() {
            break;
        }
        window.frame();
        std::thread::sleep(Duration::from_millis(1));
    }
    window.press("again");
    window.until("other", "The server did not return a model (HTTP 404).");
    assert_eq!(window.text("state"), "pending");
    window.game.uploading = false;
    window.until("state", "shown");
    assert_eq!(window.game.shown["stage"], b"moving");
    assert_eq!(window.text("clip"), "Walk 0.5");
}

#[test]
fn two_places_load_at_once_and_a_third_waits_its_turn() {
    let mut window = Window::open();
    window.press("stalled");
    window.press("attic");
    window.until("other", "shown");
    window.models.fetch = |_, stop| source("/stalled", stop);
    window.press("attic");
    window.press("cellar");
    let full = "Wait for a model request to finish before starting another place.";
    window.until("other", full);
    assert_eq!(window.models.active.len(), 2);
}

#[test]
fn stalled_downloads_hold_a_bounded_number_of_threads() {
    let mut window = Window::open();
    // A server that sends nothing leaves the thread in its read.
    window.models.fetch = |_, _| {
        std::thread::sleep(Duration::from_secs(5));
        Err("late".into())
    };
    for _ in 0..THREADS {
        window.press("load");
        assert_eq!(window.text("state"), "pending");
    }
    window.press("load");
    window.until("state", "Wait for the earlier downloads to stop.");
}

#[test]
fn a_closed_window_stops_its_downloads() {
    let mut window = Window::open();
    window.press("stalled");
    let stop = window.models.active[0]._stop.0.clone();
    drop(window);
    assert!(stop.load(Ordering::Relaxed));
}

#[test]
fn an_address_names_a_server_and_no_account() {
    for url in [
        "https://example.org/fox.model",
        "HTTPS://Example.org/fox.model#stand",
        "https://[::1]:8443/fox",
    ] {
        assert_eq!(refused(url), None, "{url}");
    }
    for url in [
        "http://example.org/fox",
        "https://",
        "https:///fox",
        "https://:443/fox",
        "https://exa mple.org/fox",
        "fox.model",
    ] {
        assert_eq!(refused(url), Some(ADDRESS), "{url}");
    }
    for url in [
        "https://fox:den@example.org/fox",
        "https://fox@example.org/fox",
    ] {
        assert_eq!(refused(url), Some(ACCOUNT), "{url}");
    }
}

/// Answer one request on this machine with `reply`.
fn served(reply: impl AsRef<[u8]>) -> String {
    let reply = reply.as_ref().to_vec();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut asked = Vec::new();
        let mut byte = [0];
        while !asked.ends_with(b"\r\n\r\n") && stream.read(&mut byte).unwrap_or(0) == 1 {
            asked.push(byte[0]);
        }
        let _ = stream.write_all(&reply);
    });
    format!("http://{address}/fox.model")
}

#[test]
fn a_download_takes_a_whole_direct_reply_within_the_limit() {
    let run = AtomicBool::new(false);
    let get = |reply: &str| fetch(&served(reply), &run, 1 << 20);
    let whole = "HTTP/1.1 200 OK\r\ncontent-length: 5\r\n\r\nmodel";
    assert_eq!(get(whole).unwrap(), b"model");
    let open = "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\nmodel";
    assert_eq!(get(open).unwrap(), b"model");
    let moved = "HTTP/1.1 302 Found\r\nlocation: /other\r\ncontent-length: 0\r\n\r\n";
    assert!(get(moved).unwrap_err().contains("HTTP 302"));
    let missing = "HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n";
    assert!(get(missing).unwrap_err().contains("HTTP 404"));
    let short = "HTTP/1.1 200 OK\r\ncontent-length: 50\r\n\r\nmodel";
    assert!(get(short).unwrap_err().contains("did not arrive"));
    let stated = "HTTP/1.1 200 OK\r\ncontent-length: 1048577\r\n\r\n";
    let large = format!(
        "HTTP/1.1 200 OK\r\nconnection: close\r\n\r\n{}",
        "m".repeat((1 << 20) + 1)
    );
    for reply in [stated, &large] {
        assert_eq!(get(reply).unwrap_err(), "The model exceeds 1 MiB.");
    }
}
