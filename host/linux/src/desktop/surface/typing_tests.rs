//! A canvas with `inputmode="text"` and an input method of the test, in a real window.
use super::super::layers::tests::{alone, Hand};
use super::*;
use crate::keymap::Value;
use glib::subclass::prelude::*;
use gtk4::{gio, Orientation};
use std::time::Duration;

/// Drafts に for N and 日本 for a space, which Enter commits. It commits the text of M only after
/// it has taken the key, and commits its draft when it is reset, as some input methods do. P writes
/// where its list goes.
#[derive(Default)]
pub struct MethodData(RefCell<&'static str>, Cell<Option<gdk::Rectangle>>);
glib::wrapper! {
    pub struct Method(ObjectSubclass<MethodData>) @extends gtk4::IMContext;
}
#[glib::object_subclass]
impl ObjectSubclass for MethodData {
    const NAME: &'static str = "ExactTestInputMethod";
    type Type = Method;
    type ParentType = gtk4::IMContext;
}
impl ObjectImpl for MethodData {}
impl MethodData {
    fn draft(&self, text: &'static str) {
        self.0.replace(text);
        self.obj().emit_by_name::<()>("preedit-changed", &[]);
    }
    fn commit(&self) {
        let text = *self.0.borrow();
        self.draft("");
        self.obj().emit_by_name::<()>("commit", &[&text]);
    }
}
impl gtk4::subclass::prelude::IMContextImpl for MethodData {
    fn filter_keypress(&self, event: &gdk::Event) -> bool {
        let Some(key) = event.downcast_ref::<gdk::KeyEvent>() else {
            return false;
        };
        if key.event_type() != gdk::EventType::KeyPress {
            return false;
        }
        match key.keyval() {
            gdk::Key::n => self.draft("に"),
            gdk::Key::space => self.draft("日本"),
            gdk::Key::Return => self.commit(),
            gdk::Key::m => {
                let method = self.obj().clone();
                glib::idle_add_local_once(move || method.emit_by_name("commit", &[&"も"]));
            }
            gdk::Key::p => {
                let [x, y, width, height] =
                    (self.1.get()).map_or([-1; 4], |at| [at.x(), at.y(), at.width(), at.height()]);
                let text = format!("{x} {y} {width} {height}");
                self.obj().emit_by_name::<()>("commit", &[&text]);
            }
            _ => return false,
        }
        true
    }
    fn set_cursor_location(&self, area: &gdk::Rectangle) {
        self.1.set(Some(*area));
    }
    fn preedit_string(&self) -> (glib::GString, gtk4::pango::AttrList, i32) {
        ((*self.0.borrow()).into(), gtk4::pango::AttrList::new(), 0)
    }
    fn reset(&self) {
        if !self.0.borrow().is_empty() {
            self.commit();
        }
    }
}

fn canvas() -> (View, Rc<Live>) {
    let view: View = glib::Object::builder().property("focusable", true).build();
    let live = Rc::new(Live {
        key: (1, 1),
        name: "typed".into(),
        runs: true,
        inbox: Arc::default(),
        ended: RefCell::default(),
        view: view.downgrade(),
        picture: RefCell::default(),
        description: RefCell::default(),
        pans: Cell::default(),
        held: RefCell::default(),
        composer: Default::default(),
        typing: RefCell::default(),
        caret: Cell::default(),
    });
    let _ = view.imp().live.set(live.clone());
    view.imp().size.set((200, 100));
    input::listen(&view, &live);
    live.types(&view, true);
    let typing = live.typing.borrow().clone().unwrap();
    typing.context.set_context_id(Some("exact-test"));
    (view, live)
}

async fn hears(live: &Live, wanted: &[&str]) {
    let mut heard = Vec::new();
    for _ in 0..250 {
        heard.extend(live.inbox.inputs().into_iter().filter_map(|input| {
            Some(match input {
                Input::Draft(text) => format!("draft {text}"),
                Input::Commit(text) => format!("commit {text}"),
                Input::Key(key) => match key.key {
                    Value::Character(letter) if key.down => format!("key {letter}"),
                    _ => format!("{} {}", key.code, key.down),
                },
                _ => return None,
            })
        }));
        if heard.len() >= wanted.len() {
            break;
        }
        glib::timeout_future(Duration::from_millis(20)).await;
    }
    assert_eq!(heard, wanted);
}

#[test]
#[ignore = "requires an isolated X11 display with xdotool"]
fn seeded_an_input_method_drafts_and_commits_once_and_a_key_that_it_takes_is_no_key() {
    let name = "surface::typing_tests::seeded_an_input_method_drafts_and_commits_once_and_a_key_that_it_takes_is_no_key";
    let shown = Rc::new(RefCell::new(None));
    let canvas_of = shown.clone();
    let hand = async move {
        let hand = Hand::opened("Typing").await;
        let (view, live, other): (View, Rc<Live>, gtk4::Button) = shown.take().unwrap();
        view.grab_focus();
        for key in ["n", "space", "Return", "a", "m"] {
            hand.key(key).await;
        }
        let word = ["draft に", "draft 日本", "commit 日本"];
        hears(
            &live,
            &[&word[..], &["key a", "KeyA false", "commit も"]].concat(),
        )
        .await;
        // The list goes below the canvas until the surface says where its cursor is.
        hand.key("p").await;
        hears(&live, &["commit 0 100 1 0"]).await;
        let (surface, shown) = unbounded();
        glib::MainContext::default().spawn_local(Live::follow(live.clone(), shown));
        surface
            .unbounded_send(Shown::Caret([40., 30., 20.]))
            .unwrap();
        glib::timeout_future(Duration::from_millis(20)).await;
        hand.key("p").await;
        hears(&live, &["commit 40 30 1 20"]).await;
        // The draft ends with the focus, whatever the input method makes of it.
        hand.key("n").await;
        hears(&live, &["draft に"]).await;
        other.grab_focus();
        hears(&live, &["commit "]).await;
        view.grab_focus();
        hand.key("n").await;
        hears(&live, &["draft に"]).await;
        live.types(&view, false);
        hears(&live, &["commit "]).await;
        hand.key("n").await;
        hears(&live, &["key n", "KeyN false"]).await;
        hand.0.close();
    };
    alone(name, hand, |title| {
        gtk4::init().map_err(|error| error.to_string())?;
        gio::IOExtensionPoint::implement("gtk-im-module", Method::static_type(), "exact-test", 0);
        let ((view, live), other) = (canvas(), gtk4::Button::with_label("Typing"));
        view.set_size_request(200, 100);
        let page = gtk4::Box::new(Orientation::Vertical, 0);
        page.append(&view);
        page.append(&other);
        canvas_of.replace(Some((view, live, other)));
        let window = Window::builder().title(title).child(&page).build();
        window.present();
        while window.is_visible() {
            glib::MainContext::default().iteration(true);
        }
        // The rest of the test runs after its window closed.
        while glib::MainContext::default().iteration(false) {}
        Ok(())
    });
}
