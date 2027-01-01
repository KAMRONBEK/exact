//! What a GTK window draws while the pointer is over an element.
use super::*;
use gtk4::{cairo, gdk, StateFlags};

const PAGE: &str = r##"component App:
  view:
    column width=400 height=300 background-color="#ffffff":
      view testId="card" width=100 height=40 box-sizing="border-box" background-color="#0000ff" border="2px solid #000000":
        :hover:
          background-color="#ff0000"
          border-bottom-color="#00ff00"
        view testId="inside" width=20 height=20 background-color="#ffff00"
      view testId="row" width=100 height=60:
        :hover:
          color="#ff0000"
          #dot:
            scale=1
            background-color="#00ff00"
        view#dot testId="dot" width=20 height=20 scale=0 background-color="#0000ff"
        text "Row" testId="label" color="#0000ff"
        text "Row" testId="inherits"
      button testId="press" appearance="none" padding=0 width=100 height=40 background-color="#0000ff" color="#ffffff":
        :hover:
          background-color="#ff0000"
          color="#00ff00"
        text "Press"
      view testId="faded" width=100 height=40 opacity=0.5 background-color="#000000" transition="opacity 1s linear":
        :hover:
          opacity=1
      button testId="off" disabled=true appearance="none" padding=0 width=100 height=40 background-color="#0000ff":
        :hover:
          background-color="#ff0000"
        text "Off"
"##;

pub(super) struct Page {
    pub(super) state: WindowState,
    targets: Vec<(&'static str, Target)>,
    /// What the window shows after each press.
    frames: std::vec::IntoIter<Frame>,
}

impl Page {
    fn open() -> Self {
        let ids = [
            "card", "inside", "row", "dot", "label", "inherits", "press", "faded", "off",
        ];
        Self::of(PAGE, &ids)
    }

    fn of(source: &str, ids: &[&'static str]) -> Self {
        Self::pressing(source, ids, None)
    }

    /// A page in which `pressed` is pressed once, for the second frame.
    pub(super) fn pressing(source: &str, ids: &[&'static str], pressed: Option<&str>) -> Self {
        let host = super::motion::boot(source);
        let targets = ids.iter().map(|&id| (id, super::target(&host, id)));
        let targets = targets.collect();
        let press = pressed.map(|id| Action::Press(super::target(&host, id)));
        let actions = [Action::Presented(1)].into_iter().chain(press);
        let actions = actions.chain([Action::End]);
        let mut frames = replies_with::<true>(host, actions, Options::default()).into_iter();
        let mut state = super::semantics::button_window(mpsc::channel().0);
        state.name = "Looks".into();
        state.window.set_default_size(400, 300);
        state.motion = Some(crate::desktop::motion::install(
            &state.window,
            state.groups.groups.clone(),
            None,
        ));
        state.present(frames.next().unwrap()).unwrap();
        state.window.present();
        composition::wait_for_editor_frame(&state.window);
        Self {
            state,
            targets,
            frames,
        }
    }

    /// Show the page after the press.
    pub(super) fn turn(&mut self) {
        for frame in self.frames.by_ref() {
            self.state.present(frame).unwrap();
        }
        self.settle();
    }

    /// Show the page after the press, and call the control that is titled `title` by `id`.
    pub(super) fn turn_to(&mut self, id: &'static str, title: &str) {
        let frames = self.frames.as_slice().iter();
        let mut controls = frames.flat_map(|frame| &frame.controls);
        let target = controls.find(|c| c.title == title).unwrap().target;
        self.targets.push((id, target));
        self.turn();
    }

    pub(super) fn settle(&self) {
        composition::wait_for_editor_frame(&self.state.window);
    }

    /// Give the window what a person does: `args` of xdotool, where `%1` is the window.
    fn input(&self, args: &[&str]) {
        let mut run = std::process::Command::new("xdotool");
        run.args(["search", "--onlyvisible", "--name", "^Looks$"]);
        let mut child = run.args(args).spawn().unwrap();
        while child.try_wait().unwrap().is_none() {
            self.settle();
        }
        assert!(child.wait().unwrap().success(), "{args:?}");
        self.settle();
    }

    /// Give the window the keyboard.
    pub(super) fn focus(&self) {
        super::semantics::wait_for_focus(&self.state.window);
        self.input(&["windowmove", "%1", "0", "0"]);
    }

    pub(super) fn key(&self, key: &str) {
        self.input(&["key", key]);
    }

    /// Move the pointer to a point of `id`, and then do `more`.
    pub(super) fn point(&self, id: &str, more: &[&str]) {
        let (dx, dy) = self.state.window.surface_transform();
        let at = gtk4::graphene::Point::new(5., 5.);
        let at = self.widget(id).compute_point(&self.state.window, &at);
        let at = at.unwrap();
        let x = (at.x() + dx as f32).to_string();
        let y = (at.y() + dy as f32).to_string();
        let to = ["mousemove", "--window", "%1", &x, &y];
        self.input(&[&to, more].concat());
    }

    pub(super) fn widget(&self, id: &str) -> Widget {
        let (_, target) = self.targets.iter().find(|(name, _)| *name == id).unwrap();
        self.state.widgets[target].widget.clone()
    }

    /// Put the pointer over `id`: GTK sets the state on the widget and on all around it.
    pub(super) fn enter(&self, id: Option<&str>) {
        for (id, _) in &self.targets {
            self.widget(id).unset_state_flags(StateFlags::PRELIGHT);
        }
        let first = id.map(|id| self.widget(id));
        for w in std::iter::successors(first, |w| w.parent()) {
            w.set_state_flags(StateFlags::PRELIGHT, false);
        }
        // A transition of a second is over well before this returns.
        let end = std::time::Instant::now() + Duration::from_millis(1200);
        while id == Some("faded") && std::time::Instant::now() < end {
            glib::MainContext::default().iteration(false);
        }
        composition::wait_for_editor_frame(&self.state.window);
    }

    pub(super) fn pixel(&self, id: &str, x: f32, y: f32) -> u32 {
        self.pixels(id, x, y, 1, 1)[0]
    }

    fn pixels(&self, id: &str, x: f32, y: f32, width: usize, height: usize) -> Vec<u32> {
        let w = self.widget(id);
        let at = w
            .compute_point(&self.state.fixed, &gtk4::graphene::Point::new(x, y))
            .unwrap();
        let paint = gtk4::WidgetPaintable::new(Some(&self.state.fixed));
        let shot = gtk4::Snapshot::new();
        gdk::prelude::PaintableExt::snapshot(&paint, &shot, 400., 300.);
        let mut image = cairo::ImageSurface::create(cairo::Format::ARgb32, 400, 300).unwrap();
        if let Some(node) = shot.to_node() {
            node.draw(&cairo::Context::new(&image).unwrap());
        }
        let stride = image.stride() as usize;
        let data = image.data().unwrap();
        let mut pixels = Vec::new();
        for row in at.y() as usize..at.y() as usize + height {
            let start = row * stride + 4 * at.x() as usize;
            let row = data[start..start + 4 * width].chunks(4);
            pixels.extend(row.map(|p| u32::from_ne_bytes(p.try_into().unwrap())));
        }
        pixels
    }

    /// Whether the text of `id` has a pixel that is more red than blue.
    fn drawn_red(&self, id: &str) -> bool {
        let w = self.widget(id);
        let text = self.pixels(id, 0., 0., w.width() as usize, w.height() as usize);
        assert!(text.iter().any(|p| p >> 24 > 128), "{id} drew nothing");
        text.iter().any(|p| (p >> 16) & 255 > (p & 255) + 64)
    }

    #[allow(deprecated)]
    pub(super) fn ink(&self, id: &str) -> [f32; 3] {
        let c = self.widget(id).style_context().color();
        [c.red(), c.green(), c.blue()]
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        self.state.window.destroy();
    }
}

const RED: u32 = 0xffff0000;
const GREEN: u32 = 0xff00ff00;
const BLUE: u32 = 0xff0000ff;

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_element_changes_while_the_pointer_is_over_it_and_what_it_holds() {
    let page = Page::open();
    let card = || [page.pixel("card", 50., 30.), page.pixel("card", 50., 39.)];
    let rest = [BLUE, 0xff000000];
    assert_eq!(card(), rest);
    for id in ["card", "inside"] {
        page.enter(Some(id));
        assert_eq!(card(), [RED, GREEN], "{id}");
        // What the box holds is drawn over the look.
        assert_eq!(page.pixel("inside", 10., 10.), 0xffffff00);
    }
    page.enter(Some("row"));
    assert_eq!(card(), rest);
    let off = page.pixel("off", 5., 5.);
    page.enter(Some("off"));
    assert_eq!(page.pixel("off", 5., 5.), off, "a disabled button");
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_element_changes_its_texts_and_the_children_that_it_names() {
    let page = Page::open();
    let row = || (page.pixel("row", 10., 10.), page.ink("inherits"));
    let (hidden, plain) = row();
    assert_eq!(hidden, 0, "a dot without a size");
    page.enter(Some("inherits"));
    assert_eq!(row(), (GREEN, [1., 0., 0.]));
    assert!(page.drawn_red("inherits"));
    assert!(!page.drawn_red("label"), "a text with its own colour");
    page.enter(Some("press"));
    assert_eq!(row(), (0, plain));
    assert_eq!(page.pixel("press", 5., 5.), RED);
    assert_eq!(page.ink("press"), [0., 1., 0.]);
}

/// Boxes whose `:hover` changes only the text colour.
const INKED: &str = r##"component App:
  view:
    column width=400 height=300:
      view testId="filled" width=100 height=40 background-color="#0000ff":
        :hover:
          color="#ff0000"
        view width=20 height=20 background-color="#ffff00"
        text "Text" testId="text"
      view testId="edged" width=100 height=40 box-sizing="border-box" border="2px solid" color="#000000":
        :hover:
          color="#ff0000"
      view testId="around" width=200 height=80 color="#000000":
        :hover:
          color="#ff0000"
        button testId="own" appearance="none" padding=0 width=100 height=40 box-sizing="border-box" border="2px solid":
          text "Own" color="#0000ff"
"##;

#[test]
fn a_box_with_only_a_hovered_text_colour_keeps_its_fill() {
    let host = super::motion::boot(INKED);
    let [filled, edged] = ["filled", "edged"].map(|id| super::target(&host, id));
    let frames = replies_with::<true>(host, [Action::End].into_iter(), Options::default());
    let Background::Fills(quads) = frames[0].background.as_ref().unwrap() else {
        panic!("a page of boxes is drawn as fills");
    };
    let drawn = |rgba| {
        let on_ground = quads.iter().filter(|q| q.rgba == rgba).count();
        let boxes = frames[0].controls.iter().filter_map(|c| c.background);
        on_ground + boxes.filter(|p| p.background_light == rgba).count()
    };
    assert_eq!([drawn(0x0000ffff), drawn(0xffff00ff)], [1, 1], "{quads:x?}");
    // A border in the text's colour changes with it, so a widget draws it.
    let control = |target| {
        frames[0]
            .controls
            .iter()
            .find(|c| c.target == target)
            .unwrap()
    };
    assert!(control(filled).background.is_none());
    assert_eq!(control(edged).background.unwrap().top, 2.);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_border_in_the_text_colour_follows_the_ink_of_its_own_box() {
    let page = Page::of(INKED, &["filled", "text", "edged", "around", "own"]);
    let edges = || ["edged", "own"].map(|id| page.pixel(id, 50., 1.));
    assert_eq!(edges(), [0xff000000; 2]);
    page.enter(Some("edged"));
    assert_eq!(edges(), [RED, 0xff000000]);
    // The pointer is over the box around the button, and not over the button.
    page.enter(Some("around"));
    assert_eq!(edges(), [0xff000000, RED]);
    page.enter(Some("own"));
    assert_eq!(edges(), [0xff000000, RED]);
    page.enter(Some("text"));
    assert_eq!(edges(), [0xff000000; 2]);
    assert_eq!(page.ink("text"), [1., 0., 0.]);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_opacity_can_rise_above_the_one_at_rest() {
    let page = Page::open();
    let alpha = || page.pixel("faded", 50., 20.) >> 24;
    assert!(alpha().abs_diff(128) < 2);
    page.enter(Some("faded"));
    assert_eq!(alpha(), 255);
}

/// The style sheet has the colour of these letters, and their run has none.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_a_moved_underline_is_as_opaque_as_letters_that_change_on_hover() {
    let page = Page::of(
        r##"component App:
  view:
    column width=400 height=300:
      text "HHHHH" testId="text" height=60 font-size=20 line-height="40px" color="#ff000080" text-decoration="underline #00ff00" text-underline-offset="6px":
        :hover:
          color="#ff0000"
"##,
        &["text"],
    );
    let line = || {
        let column = (0..60).map(|y| page.pixel("text", 30., y as f32));
        let green = column.filter(|p| p >> 8 & 255 > p >> 16 & 255);
        green.map(|p| p >> 24).max()
    };
    assert_eq!(line(), Some(0x80));
    page.enter(Some("text"));
    assert_eq!(line(), Some(0xff));
}
