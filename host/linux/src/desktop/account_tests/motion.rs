//! What moves in the window of an account (LLP 1231.000 D24).
use super::*;
use crate::desktop::motion::{player, Player};
use crate::desktop::worker::tests::semantics::button_window;
use crate::desktop::WindowState;
use std::time::Instant;

/// Notes with a picture, a fixed box and two boxes that move for ten seconds from `Leave` on. Each
/// says whose it is.
fn source() -> String {
    fixture::NOTES
        .replacen(
            "collection notes",
            "keyframes leave:\n  to opacity=0\n\ncollection notes",
            1,
        )
        .replacen(
            "  action typeDraft",
            "  action leave:\n    away = true\n    motion(\"fade\", then=leave)\n  action typeDraft",
            1,
        )
        .replacen(
            "  state draftText",
            "  state away = false\n  state draftText",
            1,
        )
        .replacen(
            "    column gap=8:\n",
            r##"    column gap=8:
      if signedIn:
        button "Leave" press=leave
        if !away:
          box width=200 height=20 -exact-exit-animation="leave 10s linear":
            text `${account.subject} leaves`
        box id="fade" width=200 height=20 opacity=(away ? 0 : 1) transition="opacity 10s linear":
          text `${account.subject} fades`
        box position="fixed" left=200 top=0 width=200 height=20:
          text `${account.subject} stays`
        box width=200 height=20 background-color="#cc3366"
        image "assets/still.png" alt="Still" width=8 height=8
"##,
            1,
        )
}

fn signs_in(account: &'static str) -> Authorize {
    Arc::new(move |step, _| granted(step, account))
}

/// A window that is launched while the person is signed in has no page to read at first.
#[test]
fn an_account_window_with_motion_opens_again_signed_in() {
    let fixture = fixture::notebook(&source()).unwrap();
    let store = Arc::new(SharedStore::new(OAuthMemoryStore::new()));
    let answers = || Answers::default();
    let (input, mut pages, ended) = answering::<true>(
        &fixture,
        &store,
        signs_in("north"),
        false,
        |_| {},
        answers(),
    );
    let outside = wait_for(&input, &mut pages, |f| target(f, "Sign in").is_some());
    input.send(Action::Presented(outside.receipt.id)).unwrap();
    let sign_in = Action::Press(target(&outside, "Sign in").unwrap());
    input.send(sign_in).unwrap();
    wait_for(&input, &mut pages, |f| target(f, "north fades").is_some());
    input.send(Action::End).unwrap();
    ended().unwrap();

    let no_login: Authorize = Arc::new(|_, _| panic!("repeated sign-in"));
    let (input, mut pages, ended) =
        answering::<true>(&fixture, &store, no_login, false, |_| {}, answers());
    let again = wait_for(&input, &mut pages, |f| target(f, "north fades").is_some());
    assert!(again.controls.iter().any(|c| c.motion.is_some()));
    input.send(Action::End).unwrap();
    ended().unwrap();
}

/// The widgets of a window that shows the pages of an account's worker.
struct Shown {
    state: WindowState,
    player: Rc<Player>,
    input: Sender<Action>,
    /// What the player tells the app of its motions.
    ends: Receiver<Action>,
    pages: Pages,
    /// The app waits for the end of a motion.
    awaited: bool,
}

impl Shown {
    fn open(input: Sender<Action>, pages: Pages) -> Self {
        let mut state = button_window(input.clone());
        let root = state.window.child().and_downcast::<gtk4::Overlay>();
        let account = opening::Collection::Account(Rc::default());
        let ground = state.ground.imp();
        ground.start_collection(Some(account), &state.window, &root.unwrap());
        let (ended, ends) = mpsc::channel();
        let player = player(&state.window, state.groups.groups.clone(), Some(ended));
        state.motion = Some(Box::new(player.clone()));
        state.window.present();
        Self {
            state,
            player,
            input,
            ends,
            pages,
            awaited: false,
        }
    }

    fn show(&mut self, frame: Frame) {
        if !frame.motions.is_empty() {
            self.state.motion.as_ref().unwrap().follow(frame.motions);
            self.awaited = true;
            return;
        }
        let (id, waits) = (frame.receipt.id, matches!(frame.screen, Screen::Waiting));
        self.state.present(frame).unwrap();
        if !waits {
            self.input.send(Action::Presented(id)).unwrap();
        }
    }

    /// Show the pages up to the first that is `wanted`, and return its button or text of `name`.
    #[track_caller]
    fn until(&mut self, name: &str, wanted: impl Fn(&Frame) -> bool) -> Option<Target> {
        loop {
            let frame = page(&mut self.pages);
            let (found, last) = (target(&frame, name), wanted(&frame));
            self.show(frame);
            if last {
                return found;
            }
        }
    }

    #[track_caller]
    fn until_awaited(&mut self) {
        while !self.awaited {
            let frame = page(&mut self.pages);
            self.show(frame);
        }
    }

    #[track_caller]
    fn press(&mut self, target: Option<Target>) {
        self.input.send(Action::Press(target.unwrap())).unwrap();
    }

    /// Only what GTK has laid out plays an exit.
    fn lay_out(&self) {
        let end = Instant::now() + Duration::from_secs(8);
        let laid_out = |n: &native::Native| n.widget.is_mapped() && n.widget.width() > 0;
        while !self.state.widgets.values().any(laid_out) {
            assert!(Instant::now() < end, "GTK laid out nothing");
            glib::MainContext::default().iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    /// Each text in the window, also in what GTK does not draw.
    fn texts(&self) -> Vec<String> {
        fn read(widget: &Widget, texts: &mut Vec<String>) {
            if let Some(label) = widget.downcast_ref::<Label>() {
                texts.extend(Some(label.text().into()).filter(|text: &String| !text.is_empty()));
            }
            let first = widget.first_child();
            std::iter::successors(first, WidgetExt::next_sibling).for_each(|w| read(&w, texts));
        }
        let mut texts = Vec::new();
        read(self.state.window.upcast_ref(), &mut texts);
        texts
    }

    fn says(&self, text: &str) -> bool {
        self.texts().iter().any(|t| t == text)
    }

    /// The first page after a change of login holds no widget of the last one.
    #[track_caller]
    fn is_empty(&self) {
        assert_eq!(self.texts(), ["Opening account…"]);
        assert!(self.state.fixed.first_child().is_none());
        assert!(self.state.widgets.is_empty() && self.state.parked.is_empty());
        assert!(self.player.idle(), "something still moves");
        assert!(
            self.ends.try_recv().is_err(),
            "the next account hears of it"
        );
        let ground = self.state.ground.imp();
        assert!(ground.node.borrow().is_none() && ground.fills.borrow().is_none());
    }
}

/// An exit and a transition of ten seconds are under way when the person signs out, when another
/// program locks the keyring, and when another program signs somebody else in.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn nothing_of_an_account_stays_in_its_window() {
    for change in ["sign out", "lock", "another account"] {
        let mut fixture = fixture::notebook(&source()).unwrap();
        let answers = requests::packaged(&fixture);
        let store = Arc::new(SharedStore::new(OAuthMemoryStore::new()));
        let (input, pages, ended) =
            answering::<true>(&fixture, &store, signs_in("north"), false, |_| {}, answers);
        let mut window = Shown::open(input.clone(), pages);
        let sign_in = window.until("Sign in", |f| target(f, "Sign in").is_some());
        window.press(sign_in);
        let leave = window.until("Leave", |f| {
            let mut photos = f.controls.iter().filter_map(|c| c.photo.as_ref());
            target(f, "north leaves").is_some() && photos.any(raster::Photo::ready)
        });
        window.lay_out();
        window.press(leave);
        let sign_out = window.until("Sign out", |f| target(f, "north leaves").is_none());
        for text in ["north leaves", "north fades", "north stays"] {
            assert!(window.says(text), "{text}: {:?}", window.texts());
        }
        assert!(!window.player.idle());
        assert!(window.state.ground.imp().fills.borrow().is_some());
        // The app says what it waits for once it knows that the page is on the screen.
        window.until_awaited();

        match change {
            "sign out" => window.press(sign_out),
            "lock" => store.backend().set_locked(true),
            _ => {
                // The other program keeps its records elsewhere.
                fixture.config.base = fixture.data.path().join("other");
                let (input, mut pages, ended) = answering::<false>(
                    &fixture,
                    &store,
                    signs_in("south"),
                    false,
                    |_| {},
                    Answers::default(),
                );
                for name in ["Sign out", "Sign in"] {
                    let shown = wait_for(&input, &mut pages, |f| target(f, name).is_some());
                    input.send(Action::Presented(shown.receipt.id)).unwrap();
                    let button = target(&shown, name).unwrap();
                    input.send(Action::Press(button)).unwrap();
                }
                wait_for(&input, &mut pages, |f| target(f, "south stays").is_some());
                input.send(Action::End).unwrap();
                ended().unwrap();
            }
        }
        input.send(Action::Wake).unwrap();
        window.until("", |f| matches!(f.screen, Screen::Waiting));
        window.is_empty();
        let next = match change {
            "another account" => "south stays",
            _ => "Sign in",
        };
        window.until(next, |f| target(f, next).is_some());
        let texts = window.texts();
        assert!(
            !texts.iter().any(|t| t.contains("north")),
            "{change}: {texts:?}"
        );
        input.send(Action::End).unwrap();
        ended().unwrap();
        window.state.window.destroy();
    }
}
