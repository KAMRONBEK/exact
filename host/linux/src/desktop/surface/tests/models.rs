//! The models of an own game between the worker of its window and the canvases.
use super::*;
use std::net::TcpListener;

const PAGE: &str = r#"component App:
  state shown = true
  state turns = 0
  mutation model as shape LoadedModel
  mutation other as shape bool
  action load(url: string):
    send model = loadModel("arena", "stage", url)
  action clear:
    send model = unloadModel("arena", "stage")
  action swap:
    shown = !shown
  action hidden(url: string):
    send model = loadModel("attic", "stage", url)
  action fill(url: string):
    send model = loadModel("arena", "stage", url)
    send other = loadModel("arena", "loft", url)
  action third:
    send other = unloadModel("arena", "cellar")
  action beside:
    send other = unloadModel("barn", "stage")
  action turn:
    turns = turns + 1
  action open:
    shown = true
    send model = unloadModel("arena", "stage")
    close()
  task waiting when turns > 0:
    after(20, open)
  view:
    column:
      button "Load" press=load("SITE")
      button "Plain" press=load("http://example.org/a.model")
      button "Clear" press=clear
      button "Swap" press=swap
      button "Hidden" press=hidden("SITE")
      button "Fill" press=fill("SITE")
      button "Third" press=third
      button "Beside" press=beside
      button "Turn" press=turn
      text `Turn ${turns}`
      text match failure(model) { case some(why) => `Refused: ${why.message}`, case none => pending(model) ? "Pending" : "Fine" }
      text match failure(other) { case some(why) => `Other: ${why.message}`, case none => pending(other) ? "Other waits" : "Other fine" }
      for clip in (model?.clips ?? []) key=clip.name:
        text `${clip.name} ${clip.duration}`
      if shown:
        canvas surface=arena() width=100 height=40
      canvas surface=barn() width=100 height=40
      box display="none":
        canvas surface=attic() width=100 height=40
"#;

fn page(site: &str, check: impl FnOnce(&mut Window)) {
    page_worker(&PAGE.replace("SITE", site), |input, pages| {
        let mut window = Window {
            input,
            pages,
            page: Frame::default(),
            passed: Vec::new(),
        };
        window.shows("Fine");
        check(&mut window);
    });
}

fn arena(page: &Frame) -> bool {
    let mut canvases = page.controls.iter().filter_map(|c| c.drawn.as_ref());
    canvases.any(|canvas| canvas.name == "arena")
}

/// The next model that the window passes on. No page comes before it.
fn model(window: &mut Window) -> thread::Model {
    assert!(window.next().is_none(), "a page came before the model");
    match window.passed.pop() {
        Some(Pass::Model(_, model)) if window.passed.is_empty() => model,
        _ => panic!("the window passed {:?}", window.heard()),
    }
}

#[test]
fn seeded_a_page_shows_a_download_that_fails_while_it_rests() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let site = format!("https://{}/a.model", server.local_addr().unwrap());
    page(&site, |window| {
        window.press("Load");
        let (asked, _) = server.accept().unwrap();
        window.shows("Pending");
        // The page rests: only the end of the download wakes the worker.
        drop(asked);
        window.until(|page| {
            let mut names = page.controls.iter().map(|c| &*c.name);
            names.any(|name| name.starts_with("Refused: The model did not arrive: "))
        });
        window.press("Plain");
        window.shows("Refused: Use an HTTPS address for the model.");
    });
}

#[test]
fn seeded_a_page_hears_what_its_game_did_with_a_model() {
    page("https://example.org/a.model", |window| {
        window.press("Clear");
        window.shows("Pending");
        let asked = model(window);
        assert_eq!((&*asked.place, asked.bundle.is_none()), ("stage", true));
        asked
            .reply
            .tell(Ok(Some(vec![("Walk".into(), 0.5), ("Run".into(), 2.)])));
        window.shows("Walk 0.5");
        assert!(target(&window.page, "Run 2").is_some());
        window.press("Clear");
        window.shows("Pending");
        drop(model(window));
        window.shows("Refused: The game ended.");
    });
}

/// The action that shows the canvas runs while the display still has an earlier page.
#[test]
fn seeded_a_model_waits_for_the_page_that_shows_its_canvas() {
    page("https://example.org/a.model", |window| {
        window.press("Swap");
        window.until(|page| !arena(page));
        window.heard();
        window.press("Turn");
        let flying = loop {
            let page = window.next().expect("no canvas has a model yet");
            if target(&page, "Turn 1").is_some() {
                break page;
            }
            window.present(page);
        };
        // The timer runs before the window has painted the page. Its `close` goes out at once.
        while window.next().is_none_or(|page| !page.closes) {}
        window.present(flying);
        window.until(arena);
        assert_eq!(window.heard(), [""; 0]);
        model(window).reply.tell(Ok(None));
        window.shows("Fine");
    });
}

/// The window has no view of such a canvas, and so no game for the model.
#[test]
fn seeded_a_canvas_that_is_not_displayed_downloads_no_model() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let site = format!("https://{}/a.model", server.local_addr().unwrap());
    page(&site, |window| {
        window.press("Hidden");
        window.shows("Refused: Show the game before changing a model.");
        assert_eq!(window.heard(), [""; 0]);
        server.set_nonblocking(true).unwrap();
        assert!(server.accept().is_err(), "the window asked the server");
    });
}

#[test]
fn seeded_each_canvas_has_two_places_at_once() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let site = format!("https://{}/a.model", server.local_addr().unwrap());
    page(&site, |window| {
        window.press("Fill");
        let _downloads = [server.accept().unwrap(), server.accept().unwrap()];
        window.shows("Other waits");
        window.press("Third");
        window.shows("Other: Wait for a model request to finish before starting another place.");
        window.press("Beside");
        window.shows("Other waits");
        model(window).reply.tell(Ok(None));
        window.shows("Other fine");
    });
}
