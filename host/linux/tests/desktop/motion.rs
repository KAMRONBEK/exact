//! Boxes on their way to a new style, in a window whose clock the test steps.
use super::*;
use crate::desktop::motion::{player, Motion, Moved, Player};
use gtk4::{graphene::Point, PickFlags};

#[path = "drags.rs"]
mod drags;
#[path = "motion_ends.rs"]
mod ends;
#[path = "motion_return.rs"]
mod motion_return;
#[path = "motion_start.rs"]
mod start;
#[path = "visibility.rs"]
mod visibility;

const CARD: &str = r##"component App:
  state open = false
  action toggle:
    open = !open
  view:
    column width=400 height=300:
      column width=300 height=100 background-color="#eeeeee":
        button(testId="card", press=toggle, appearance="none", padding=0, width=100, height=40, opacity=(open ? 1 : 0), translate=(open ? "100px 50%" : "0 0"), scale=(open ? "2 1" : "1 1"), rotate=(open ? "90deg" : "0deg"), background-color=(open ? "#0000ff" : "#ff0000"), transition="all 9s, opacity 1s linear, translate 1s linear, scale 1s linear, rotate 1s linear, background-color 1s linear"):
          text "Card"
"##;

pub(super) fn boot(source: &str) -> Host<(), impl Http> {
    let plan = contract::compile(source).unwrap();
    Host::boot_product(plan, "/", (), (), (400, 300), api::desktop_links()).unwrap()
}

struct Stage {
    state: WindowState,
    player: Rc<Player>,
    frames: std::vec::IntoIter<Frame>,
    widget: Option<Widget>,
}

impl Stage {
    fn open(source: &str, id: &str, presses: usize, held: bool) -> Self {
        let host = boot(source);
        let target = super::target(&host, id);
        let press = super::target(&host, if source.contains("go\"") { "go" } else { id });
        let turns = (1..).flat_map(|n| [Action::Presented(n), Action::Press(press)]);
        let actions = turns.take(presses * 2).chain([Action::End]);
        let frames = replies_with::<true>(host, actions, Options::default());
        assert_eq!(frames.len(), presses + 1);
        Self::show(frames, target, held)
    }

    fn show(frames: Vec<Frame>, target: Target, held: bool) -> Self {
        let mut state = super::semantics::button_window(mpsc::channel().0);
        state.window.set_default_size(400, 300);
        let player = player(&state.window, state.groups.groups.clone(), None);
        player.held.set(held);
        state.motion = Some(Box::new(player.clone()));
        state.gesture = Some(gesture::attach);
        let mut stage = Self {
            state,
            player,
            frames: frames.into_iter(),
            widget: None,
        };
        stage.next();
        stage.widget = Some(stage.state.widgets[&target].widget.clone());
        stage.state.window.present();
        stage.wait();
        stage
    }

    fn next(&mut self) {
        let frame = self.frames.next().unwrap();
        self.state.present(frame).unwrap();
    }

    fn wait(&self) {
        composition::wait_for_editor_frame(&self.state.window);
    }

    fn at(&self, now: f64) {
        self.player.step(now);
        self.wait();
    }

    fn widget(&self) -> Widget {
        self.widget.clone().unwrap()
    }

    #[allow(deprecated)]
    fn ground(&self) -> Option<gsk::RenderNode> {
        let w = native::front(&self.widget()).clone();
        let snapshot = gtk4::Snapshot::new();
        let (wide, high) = (w.width().into(), w.height().into());
        snapshot.render_background(&w.style_context(), 0., 0., wide, high);
        snapshot.to_node()
    }

    /// The color of the most opaque pixel that the widget draws.
    fn ink(&self) -> u32 {
        let w = self.widget();
        let (wide, high) = (w.width() as usize, w.height() as usize);
        let snapshot = gtk4::Snapshot::new();
        gtk4::WidgetPaintable::new(Some(&w)).snapshot(&snapshot, wide as f64, high as f64);
        let area = gtk4::graphene::Rect::new(0., 0., wide as f32, high as f32);
        let renderer = self.state.window.renderer().unwrap();
        let texture = renderer.render_texture(snapshot.to_node().unwrap(), Some(&area));
        let mut pixels = vec![0; wide * high * 4];
        gdk::prelude::TextureExtManual::download(&texture, &mut pixels, wide * 4);
        let solid = pixels.chunks_exact(4).max_by_key(|p| p[3]).unwrap();
        u32::from_be_bytes([solid[2], solid[1], solid[0], solid[3]])
    }

    /// The opacity, the center in the page, the drawn length of the top edge and the fill.
    fn seen(&self) -> (f64, [f32; 2], f32, u32) {
        let w = self.widget();
        let (wide, high) = (w.width() as f32, w.height() as f32);
        let map = |x, y| {
            w.compute_point(&self.state.fixed, &Point::new(x, y))
                .unwrap()
        };
        let (a, b, center) = (map(0., 0.), map(wide, 0.), map(wide / 2., high / 2.));
        let fill = self
            .ground()
            .and_then(|n| n.downcast::<gsk::ColorNode>().ok())
            .map(|n| {
                let c = n.color();
                u32::from_be_bytes(
                    [c.red(), c.green(), c.blue(), c.alpha()].map(|v| (v * 255.).round() as u8),
                )
            });
        (
            w.opacity(),
            [center.x(), center.y()],
            (b.x() - a.x()).hypot(b.y() - a.y()),
            fill.unwrap_or(0),
        )
    }

    #[track_caller]
    fn expect(&self, (opacity, center, edge, fill): (f64, [f32; 2], f32, u32)) {
        let seen = self.seen();
        let near = |a: f32, b: f32| (a - b).abs() < 0.6;
        assert!(
            near(seen.0 as f32, opacity as f32 + 0.)
                && (seen.0 - opacity).abs() < 0.01
                && near(seen.1[0], center[0])
                && near(seen.1[1], center[1])
                && near(seen.2, edge)
                && seen.3 == fill,
            "{seen:x?}, not {opacity} {center:?} {edge} {fill:x}"
        );
    }

    /// What a pointer at this place in the page would press.
    fn hits(&self, x: f64, y: f64) -> bool {
        let hit = self.state.fixed.pick(x, y, PickFlags::DEFAULT);
        hit.is_some_and(|w| w == self.widget() || w.is_ancestor(&self.widget()))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        self.state.window.destroy();
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_transition_moves_a_box_and_its_press_together() {
    moves_together(CARD);
}

/// The button inside the element's widget draws the fill.
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_transition_moves_and_paints_a_button_with_actions() {
    let source = CARD.replace("press=toggle,", "press=toggle, aria-actions=\"share\",");
    let share = "      button \"Share\" id=\"share\" press=toggle\n";
    moves_together(&(source + share));
}

fn moves_together(source: &str) {
    let mut stage = Stage::open(source, "card", 2, true);
    let start = (0., [50., 20.], 100., 0xff0000ff);
    stage.expect(start);
    assert!(stage.hits(5., 5.) && !stage.hits(150., 110.));
    let place = stage.state.fixed.child_transform(&stage.widget());
    stage.next();
    stage.wait();
    // The change waits for the first frame that shows it.
    stage.expect(start);
    stage.at(10.);
    stage.expect(start);
    stage.at(10.25);
    stage.expect((0.25, [75., 25.], 125., 0xbf0040ff));
    stage.at(10.5);
    let half = (0.5, [100., 30.], 150., 0x800080ff);
    stage.expect(half);
    // Halfway back it takes half the time, from where it is on screen.
    stage.next();
    stage.wait();
    stage.expect(half);
    stage.at(20.);
    stage.expect(half);
    stage.at(20.25);
    stage.expect((0.25, [75., 25.], 125., 0xbf0040ff));
    stage.at(20.5);
    stage.expect(start);
    assert_eq!(stage.player.step(20.5), None);
    assert_eq!(stage.state.fixed.child_transform(&stage.widget()), place);
}

/// The calculation of a `translate` takes bytes that these records have free without it.
#[test]
#[cfg(target_pointer_width = "64")]
fn a_calculated_translate_adds_nothing_to_the_records_of_a_box() {
    let style = size_of::<exact_core_engine::MotionStyle>();
    assert_eq!(
        [style, size_of::<Motion>(), size_of::<Moved>()],
        [152, 280, 976]
    );
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_resized_window_moves_a_box_without_its_transition() {
    let host = boot(
        r##"component App:
  state open = false
  action toggle:
    open = !open
  view:
    column:
      button testId="card" press=toggle appearance="none" padding=0 width=100 height=40 background-color="#ff0000" translate=(open ? "0 0" : "0 min(50vh, 100px)") transition="translate 1s linear":
        text "Card"
"##,
    );
    let card = super::target(&host, "card");
    let actions = [
        Action::Presented(1),
        Action::Size(400, 120),
        Action::Presented(2),
        Action::Press(card),
        Action::End,
    ];
    let frames = replies_with::<true>(host, actions, Options::default());
    assert_eq!(frames.len(), 3);
    let mut stage = Stage::show(frames, card, true);
    let at = |y| (1., [50., y], 100., 0xff0000ff);
    stage.expect(at(120.));
    stage.next();
    stage.wait();
    stage.expect(at(80.));
    assert_eq!(stage.player.step(10.), None);
    // The app's own change plays.
    stage.next();
    stage.wait();
    stage.at(20.);
    stage.expect(at(80.));
    stage.at(20.5);
    stage.expect(at(50.));
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_moved_box_takes_the_press_where_it_is_drawn() {
    let mut stage = Stage::open(CARD, "card", 1, true);
    stage.next();
    stage.at(10.);
    stage.at(11.);
    stage.expect((1., [150., 40.], 200., 0x0000ffff));
    // Turned upright and twice as long, it reaches past the box around it.
    assert!(stage.hits(150., 130.) && stage.hits(135., 5.));
    assert!(!stage.hits(5., 5.) && !stage.hits(125., 40.));
    // A new layout keeps it there.
    stage.state.fixed.queue_resize();
    stage.wait();
    stage.expect((1., [150., 40.], 200., 0x0000ffff));
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_uneven_linear_and_spring_keep_their_own_course() {
    let moving = |easing: &str| {
        let transition = format!("translate {easing}");
        let source = CARD
            .replace("100px 50%", "100px 0")
            .replace("translate 1s linear", &transition);
        let mut stage = Stage::open(&source, "card", 1, true);
        stage.next();
        stage.at(10.);
        stage
    };
    // Half the time gives a fifth of the way.
    let stage = moving("1s linear(0, 0.2 50%, 1)");
    for (now, x) in [(10.25, 60.), (10.5, 70.), (10.75, 110.), (11., 150.)] {
        stage.at(now);
        assert!(
            (stage.seen().1[0] - x).abs() < 0.6,
            "{now}: {:?}",
            stage.seen()
        );
    }
    drop(stage);
    // A stiffness of 180, a damping of 12 and a mass of 1 decay by 6 a second and swing at 12
    // radians a second, past the end and back.
    let stage = moving("0s -exact-spring(180, 12, 1)");
    for after in [0.05_f32, 0.1, 0.25, 0.5] {
        stage.at(10. + f64::from(after));
        let left = (-6. * after).exp() * ((12. * after).cos() + 0.5 * (12. * after).sin());
        let x = 50. + 100. * (1. - left);
        assert!(
            (stage.seen().1[0] - x).abs() < 0.6,
            "{after}: {x} {:?}",
            stage.seen()
        );
    }
    stage.at(20.);
    assert_eq!(stage.player.step(20.), None);
    assert!((stage.seen().1[0] - 150.).abs() < 0.6);
}

#[cfg(all(feature = "origin", feature = "commands"))]
const SHELF: &str = r##"type Note = {
  id: string,
  title: string,
}
collection notes: Note key id origin:
  order (id)
component Notebook:
  state chosen = false
  action add:
    write added = notes.add(Note(title="Tea"))
  action choose:
    chosen = !chosen
  view:
    column width=400 height=300:
      if !pending(notes):
        button "Add" press=add height=40
      button "Choose" press=choose height=40
      list virtualized=true height=200 estimated-item-height=48:
        for n in notes:
          row height=48 opacity=(chosen ? 1 : 0.2) transition="opacity 1s linear":
            text n.title
"##;

#[cfg(all(feature = "origin", feature = "commands"))]
#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_row_of_a_collection_fades_in_its_place() {
    use crate::desktop::origin::tests as origin;
    let project = tempfile::tempdir().unwrap();
    let row = |f: &Frame| {
        f.controls
            .iter()
            .find(|c| c.motion.is_some())
            .map(|c| c.target)
    };
    let mut frames = Vec::new();
    origin::device(project.path(), SHELF, Default::default(), |input, pages| {
        let first = origin::wait_for(input, pages, |f| origin::target(f, "Add").is_some());
        input.send(Action::Presented(first.receipt.id)).unwrap();
        let add = origin::target(&first, "Add").unwrap();
        input.send(Action::Press(add)).unwrap();
        let shown = origin::wait_for(input, pages, |f| row(f).is_some());
        input.send(Action::Presented(shown.receipt.id)).unwrap();
        let choose = origin::target(&shown, "Choose").unwrap();
        input.send(Action::Press(choose)).unwrap();
        let target = row(&shown).unwrap();
        frames.push(shown);
        frames.push(origin::wait_for(input, pages, |f| {
            f.controls
                .iter()
                .any(|c| c.target == target && c.meta.opacity == 1.)
        }));
    });
    let target = row(&frames[0]).unwrap();
    let mut stage = Stage::show(frames, target, true);
    let place = stage.seen().1;
    let fades = |stage: &Stage, opacity: f64| {
        let seen = stage.seen();
        assert!(
            (seen.0 - opacity).abs() < 0.01 && seen.1 == place,
            "{seen:?}"
        );
    };
    fades(&stage, 0.2);
    stage.next();
    stage.at(10.);
    fades(&stage, 0.2);
    stage.at(10.5);
    fades(&stage, 0.6);
    stage.at(11.);
    fades(&stage, 1.);
    assert_eq!(stage.player.step(11.), None);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_label_moves_with_its_button_and_fades_on_its_own() {
    let label = "text \"Card\" opacity=(open ? 1 : 0) transition=\"opacity 2s linear\"";
    let source = CARD
        .replace("text \"Card\"", label)
        .replace("100px 50%", "100px 0")
        .replace("90deg", "0deg")
        .replace("2 1", "1 1");
    let mut stage = Stage::open(&source, "card", 1, true);
    let button = stage.widget();
    let labels = stage.state.widgets.values().map(|n| n.widget.clone());
    let label = labels.into_iter().find(|w| w.is::<Label>()).unwrap();
    let left = |w: &Widget| w.compute_bounds(&stage.state.fixed).unwrap().x();
    let (from, inside) = (left(&button), left(&label) - left(&button));
    stage.next();
    stage.at(10.);
    stage.at(10.5);
    let left = |w: &Widget| w.compute_bounds(&stage.state.fixed).unwrap().x();
    assert_eq!(left(&button) - from, 50.);
    assert_eq!(left(&label) - left(&button), inside);
    assert!((button.opacity() - 0.5).abs() < 0.01 && (label.opacity() - 0.25).abs() < 0.01);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_row_that_replaces_a_moving_one_starts_at_its_own_place() {
    let source = r##"component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column width=400 height=300:
      button "Next" testId="go" press=next height=40
      list virtualized=true height=200 estimated-item-height=40:
        for n in (step < 2 ? ["a", "c"] : ["b", "c"]) key=n:
          row height=40 testId=`row-${n}` opacity=(step == 1 && n == "a" ? 1 : 0.2) translate=(step == 1 && n == "a" || step == 3 ? "100px 0" : "0 0") transition="translate 1s linear, opacity 1s linear":
            button n press=next width=100 height=40 appearance="none" background-color="#ff0000"
"##;
    let mut stage = Stage::open(source, "row-a", 3, true);
    let rest = stage.seen();
    stage.next();
    stage.at(10.);
    stage.at(10.5);
    let half = stage.seen();
    assert_eq!((half.0 * 10., half.1[0]), (6., rest.1[0] + 50.));
    let gone = stage.widget();
    let mut next = stage.frames.as_slice()[0].controls.iter();
    let new = next.find(|c| c.motion.is_some()).unwrap().target;
    stage.next();
    assert!(gone.root().is_none());
    stage.widget = Some(stage.state.widgets[&new].widget.clone());
    stage.wait();
    assert_eq!(stage.seen(), rest);
    assert_eq!(stage.player.step(10.6), None);
    assert_eq!(stage.seen(), rest);
    // Its own change starts from there, on a new clock.
    stage.next();
    stage.at(20.);
    assert_eq!(stage.seen().1, rest.1);
    stage.at(20.5);
    assert_eq!(stage.seen().1[0], rest.1[0] + 50.);
}

const AWNING: &str = r##"keyframes sway:
  0% transform="skewX(-3deg) scaleY(1.06)"
  35% transform="skewX(2deg) scaleY(1)"
  65% transform="skewX(-1deg) scaleY(1)"
  100% transform="skewX(0deg) scaleY(1)"

component App:
  state open = false
  action toggle:
    open = !open
  view:
    column width=400 height=300 padding=20:
      button(testId="card", press=toggle, appearance="none", padding=0, width=200, height=200, background-color="#ff0000", transform-origin="50% 0", MOTION):
        text "Awning"
"##;

impl Stage {
    /// A box of 200 by 200 at (20, 20) is drawn with this matrix about the middle of its top.
    #[track_caller]
    fn sheared(&self, [a, b, c, d]: [f32; 4]) {
        for (x, y) in [(0., 0.), (200., 0.), (0., 200.), (200., 200.)] {
            let widget = self.widget();
            let seen = widget.compute_point(&self.state.fixed, &Point::new(x, y));
            let seen = seen.unwrap();
            let (left, top) = (x - 100., y);
            let want = [120. + a * left + c * top, 20. + b * left + d * top];
            assert!(
                (seen.x() - want[0]).abs() < 0.02 && (seen.y() - want[1]).abs() < 0.02,
                "({x}, {y}) is at {seen:?}, not {want:?}"
            );
        }
    }

    /// Whether the page shows the awning's red at each place.
    fn red<const N: usize>(&self, places: [(usize, usize); N]) -> [bool; N] {
        self.pixels(places).map(|pixel| pixel == [0, 0, 255, 255])
    }

    /// The blue, green, red and alpha that the page shows at each place.
    fn pixels<const N: usize>(&self, places: [(usize, usize); N]) -> [[u8; 4]; N] {
        let page = self.state.fixed.upcast_ref::<Widget>();
        let (wide, high) = (page.width(), page.height());
        let snapshot = gtk4::Snapshot::new();
        gtk4::WidgetPaintable::new(Some(page)).snapshot(&snapshot, wide.into(), high.into());
        let renderer = gsk::CairoRenderer::new();
        renderer.realize(None::<&gdk::Surface>).unwrap();
        let area = gtk4::graphene::Rect::new(0., 0., wide as f32, high as f32);
        let picture = renderer.render_texture(snapshot.to_node().unwrap(), Some(&area));
        renderer.unrealize();
        let row = wide as usize * 4;
        let mut pixels = vec![0; row * high as usize];
        picture.download(&mut pixels, row);
        places.map(|(x, y)| pixels[y * row + x * 4..][..4].try_into().unwrap())
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_sheared_box_takes_the_press_where_it_is_drawn() {
    let tan = |degrees: f32| degrees.to_radians().tan();
    let still = |list: &str| AWNING.replace("MOTION", &format!("transform=\"{list}\""));
    let stage = Stage::open(&still("skewX(-30deg) scaleY(1.06)"), "card", 0, true);
    stage.sheared([1., 0., tan(-30.) * 1.06, 1.06]);
    // Its foot is 122 px to the left.
    assert!(stage.hits(30., 200.) && stage.hits(80., 228.));
    assert!(!stage.hits(210., 200.));
    // Its top right corner has stayed, and its lower right corner has left a gap.
    assert_eq!(
        stage.red([(216, 21), (210, 200), (222, 21)]),
        [true, false, false]
    );
    assert_eq!(stage.red([(90, 228), (106, 228)]), [true, false]);
    drop(stage);
    // The list comes after the box's own turn.
    let source = still("skewX(30deg)\", rotate=\"90deg");
    let stage = Stage::open(&source, "card", 0, true);
    stage.sheared([0., 1., -1., tan(30.)]);
    drop(stage);
    let stage = Stage::open(&still("matrix(0, 1, 2, 0, 0, 0)"), "card", 0, true);
    stage.sheared([0., 1., 2., 0.]);
    drop(stage);
    // A matrix without an inverse draws nothing.
    let stage = Stage::open(&still("skewX(45deg) scaleX(0)"), "card", 0, true);
    assert!(!stage.widget().is_mapped() && !stage.hits(120., 100.));
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_awning_sways_by_its_angles() {
    let sway = |easing: &str| {
        let motion = format!("animation=(open ? \"sway 1s {easing} both\" : \"none\")");
        AWNING.replace("MOTION", &motion)
    };
    let mut stage = Stage::open(&sway("linear"), "card", 1, true);
    stage.next();
    stage.at(10.);
    stage.sheared([1., 0., -0.055552, 1.06]);
    // Halfway to the second stop: the tangents and not the angles would give -0.010316.
    stage.at(10.175);
    stage.sheared([1., 0., -0.008989, 1.03]);
    // The lower corners, at 20 - 1.8 and 220 - 1.8.
    let foot = [(17, 224), (19, 224), (216, 224), (219, 224)];
    assert_eq!(stage.red(foot), [false, true, true, false]);
    stage.at(11.);
    stage.sheared([1., 0., 0., 1.]);
    assert_eq!(stage.player.step(11.), None);
    drop(stage);
    // Chrome's own matrix a quarter of the way, from `transform-chrome.tsv`.
    let mut stage = Stage::open(&sway("ease-out"), "card", 1, true);
    stage.next();
    stage.at(10.);
    stage.at(10.25);
    stage.sheared([1., 0., 0.024721, 1.00713]);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_changed_list_moves_by_its_angle_and_takes_the_press() {
    // Without a value the box still has a place to come from and to go to.
    for rest in ["\"none\"", "none"] {
        let motion = format!(
            "transform=(open ? \"skewX(-60deg)\" : {rest}), transition=\"transform 1s linear\""
        );
        let mut stage = Stage::open(&AWNING.replace("MOTION", &motion), "card", 2, true);
        let half = [1., 0., -(30f32.to_radians().tan()), 1.];
        stage.next();
        stage.at(10.);
        stage.sheared([1., 0., 0., 1.]);
        stage.at(10.5);
        stage.sheared(half);
        assert!(stage.hits(30., 200.) && !stage.hits(210., 200.));
        // Halfway back it takes half the time, from where it is on screen.
        stage.next();
        stage.wait();
        stage.sheared(half);
        stage.at(20.);
        stage.at(20.25);
        stage.sheared([1., 0., -(15f32.to_radians().tan()), 1.]);
        stage.at(20.5);
        stage.sheared([1., 0., 0., 1.]);
        assert_eq!(stage.player.step(20.5), None);
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_list_is_at_its_end_at_once_with_animations_off() {
    let settings = gtk4::Settings::default().unwrap();
    let upright = [1., 0., 0., 1.];
    let list =
        "transform=(open ? \"skewX(-60deg)\" : \"none\"), transition=\"transform 1s linear\"";
    let mut stage = Stage::open(&AWNING.replace("MOTION", list), "card", 1, true);
    stage.next();
    stage.at(10.);
    stage.at(10.5);
    settings.set_gtk_enable_animations(false);
    stage.wait();
    stage.sheared([1., 0., -(60f32.to_radians().tan()), 1.]);
    assert_eq!(stage.player.step(10.5), None);
    settings.set_gtk_enable_animations(true);
    drop(stage);
    let lean = AWNING.replace("skewX(0deg)", "skewX(45deg)");
    for (count, end) in [("both", [1., 0., 1., 1.]), ("infinite both", upright)] {
        let motion = format!("animation=\"sway 1s linear {count}\"");
        let stage = Stage::open(&lean.replace("MOTION", &motion), "card", 0, true);
        stage.at(10.);
        stage.at(10.175);
        stage.sheared([1., 0., -0.008989, 1.03]);
        settings.set_gtk_enable_animations(false);
        stage.wait();
        stage.sheared(end);
        settings.set_gtk_enable_animations(true);
    }
}

const KEYFRAMES: &str = r##"keyframes turn:
  from rotate="0deg" scale=1 translate="0 0" opacity=0 background-color="#000000"
  to rotate="180deg" scale="1.5 0.5" translate="10px 50%" opacity=1 background-color="#ffffff"

component App:
  state busy = true
  action stop:
    busy = !busy
  view:
    column width=400 height=300:
      button "Stop" testId="go" press=stop width=80 height=40
      box testId="spinner" width=40 height=20 background-color="#0000ff" animation=(busy ? "turn 1s linear COUNT" : "none")
"##;

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_keyframes_play_until_the_app_stops_them() {
    let source = KEYFRAMES.replace("COUNT", "infinite");
    let mut stage = Stage::open(&source, "spinner", 1, true);
    stage.at(5.);
    stage.expect((0., [20., 50.], 40., 0x000000ff));
    for turn in [5.5, 7.5] {
        stage.at(turn);
        stage.expect((0.5, [25., 55.], 50., 0x808080ff));
    }
    stage.next();
    stage.wait();
    stage.expect((1., [20., 50.], 40., 0x0000ffff));
    assert_eq!(stage.player.step(8.), None);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_keyframes_take_the_colors_of_the_dark_scheme_around_the_box() {
    let source = KEYFRAMES
        .replace("COUNT", "infinite")
        .replace("\"#000000\"", "\"light-dark(#ff0000, #000000)\"")
        .replace("height=300", "height=300 color-scheme=\"dark\"");
    let stage = Stage::open(&source, "spinner", 0, true);
    stage.at(5.);
    stage.expect((0., [20., 50.], 40., 0x000000ff));
    stage.at(5.5);
    stage.expect((0.5, [25., 55.], 50., 0x808080ff));
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_fill_that_fades_out_keeps_its_round_corners() {
    let source = CARD
        .replace("padding=0", "padding=0, border-radius=8")
        .replace("#0000ff", "transparent");
    let mut stage = Stage::open(&source, "card", 1, true);
    let round = |stage: &Stage| {
        let ground = stage.ground();
        ground.is_some_and(|n| n.node_type() == gsk::RenderNodeType::RoundedClipNode)
    };
    assert!(round(&stage));
    stage.next();
    stage.at(10.);
    assert!(round(&stage));
    stage.at(10.5);
    assert!(round(&stage));
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_animations_off_show_the_end_at_once() {
    let settings = gtk4::Settings::default().unwrap();
    settings.set_gtk_enable_animations(false);
    let mut stage = Stage::open(CARD, "card", 1, true);
    stage.next();
    stage.wait();
    stage.expect((1., [150., 40.], 200., 0x0000ffff));
    let end = (1., [30., 60.], 60., 0xffffffff);
    let rest = (1., [20., 50.], 40., 0x0000ffff);
    for (count, shown) in [("2 both", end), ("2", rest), ("infinite both", rest)] {
        let source = KEYFRAMES.replace("COUNT", count);
        let stage = Stage::open(&source, "spinner", 0, true);
        stage.expect(shown);
    }
    // Turning them off ends what plays, and turning them on starts it.
    settings.set_gtk_enable_animations(true);
    let source = KEYFRAMES.replace("COUNT", "infinite");
    let stage = Stage::open(&source, "spinner", 0, true);
    stage.at(5.);
    stage.at(5.5);
    settings.set_gtk_enable_animations(false);
    stage.wait();
    stage.expect(rest);
    settings.set_gtk_enable_animations(true);
    stage.at(6.);
    assert_ne!(stage.seen().3, rest.3);
}

const EXIT: &str = r##"keyframes leave:
  to opacity=0 translate="100px 50%" background-color="#0000ff"

component App:
  state step = 0
  action next:
    step = step + 1
  view:
    column width=400 height=300:
      button "Next" testId="go" press=next width=80 height=40
      if step < 2:
        column transition="opacity 1s" width=200:
          if step == 0:
            button(testId="card", press=next, appearance="none", padding=0, width=100, height=40, opacity=0.8, background-color="#ff0000", -exact-exit-animation="leave 1s linear"):
              view background-color="#00ff00" height=20
              text "Card"
      text "After" testId="after"
"##;

pub(super) fn hidden_from_assistive_technology(widget: &Widget) -> bool {
    use gtk4::ffi;
    // GTK's variadic check takes a `gboolean` and returns an owned mismatch.
    let mismatch: Option<glib::GString> = unsafe {
        glib::translate::from_glib_full(ffi::gtk_test_accessible_check_state(
            widget.upcast_ref::<gtk4::Accessible>().as_ptr(),
            ffi::GTK_ACCESSIBLE_STATE_HIDDEN,
            glib::ffi::GTRUE,
        ))
    };
    mismatch.is_none()
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_gone_box_plays_its_exit_out_of_the_layout() {
    let mut stage = Stage::open(EXIT, "card", 1, true);
    let card = stage.widget();
    let parent = card.parent().unwrap();
    let start = (0.8, [50., 60.], 100., 0xff0000ff);
    stage.at(5.);
    stage.expect(start);
    assert!(stage.hits(50., 60.) && card.grab_focus());
    assert!(!hidden_from_assistive_technology(&card));
    stage.next();
    stage.wait();
    // The rest of the page has moved, and nothing reaches the box.
    let after = stage
        .state
        .widgets
        .values()
        .find(|n| n.widget.is::<Label>());
    let bounds = after.unwrap().widget.compute_bounds(&stage.state.fixed);
    assert_eq!(bounds.unwrap().y(), 40.);
    assert!(!stage.hits(50., 60.) && !card.grab_focus());
    assert!(gtk4::prelude::GtkWindowExt::focus(&stage.state.window).is_none());
    assert!(hidden_from_assistive_technology(&card));
    // Its container has shrunk and does not cut it off.
    assert_eq!((parent.width(), parent.height()), (200, 0));
    assert_eq!(parent.overflow(), gtk4::Overflow::Visible);
    stage.at(10.);
    stage.expect(start);
    stage.at(10.5);
    stage.expect((0.4, [100., 70.], 100., 0x800080ff));
    assert!(card.first_child().is_some_and(|face| face.is_mapped()));
    assert_eq!(stage.player.step(11.), None);
    assert!(card.parent().is_none() && parent.root().is_some());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_exit_plays_in_a_fading_box_that_it_leaves_empty() {
    for style in [
        "opacity=0.5",
        "opacity=(step < 9 ? 1 : 0.5)",
        "opacity=0.5 background-color=\"#ffffff\"",
    ] {
        let source = EXIT.replace("transition=\"opacity 1s\"", style);
        let mut stage = Stage::open(&source, "card", 1, true);
        let card = stage.widget();
        let around = card.parent().unwrap();
        stage.next();
        stage.at(10.);
        assert!(card.root().is_some(), "{style}: the exit was dropped");
        assert_eq!(card.parent(), Some(around.clone()), "{style}");
        stage.at(10.5);
        assert!((card.opacity() - 0.4).abs() < 0.01, "{style}");
        assert_eq!(stage.player.step(11.), None);
        assert!(card.root().is_none() && around.root().is_some(), "{style}");
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_departing_composer_shrinks_with_its_text_and_button() {
    // "Shrink a departing box" in the guide.
    let source = r##"keyframes shrink:
  from scale=1 opacity=1
  to scale="0.4 0.55" opacity=0

component App:
  state calling = false
  action start:
    calling = true
  view:
    column:
      button "Call" testId="go" press=start
      if calling:
        box width=120 height=44:
          text "In call"
      else:
        row testId="composer" width=300 height=80 -exact-exit-animation="shrink 200ms linear both":
          text "Draft"
          button "Send" press=start
"##;
    let mut stage = Stage::open(source, "composer", 1, true);
    let composer = stage.widget();
    let mut inside: Vec<Widget> = Vec::new();
    let mut next = composer.first_child();
    while let Some(w) = next {
        next = w.next_sibling();
        inside.push(w);
    }
    assert_eq!(inside.len(), 2);
    let rest = stage.seen().1;
    stage.next();
    stage.at(10.);
    stage.at(10.1);
    stage.expect((0.5, rest, 210., 0));
    assert!(inside.iter().all(|w| w.is_mapped()));
    let pill = stage.state.fixed.pick(20., 60., PickFlags::DEFAULT);
    assert!(pill.is_none_or(|w| !w.is_ancestor(&composer)));
    for _ in 0..4 {
        stage
            .state
            .window
            .child_focus(gtk4::DirectionType::TabForward);
        let focus = gtk4::prelude::GtkWindowExt::focus(&stage.state.window);
        assert!(focus.is_none_or(|w| !w.is_ancestor(&composer)));
    }
    assert_eq!(stage.player.step(10.2), None);
    assert!(composer.root().is_none());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_exit_ends_with_the_container_it_plays_in() {
    let mut stage = Stage::open(EXIT, "card", 2, true);
    let card = stage.widget();
    stage.next();
    stage.at(10.);
    stage.at(10.5);
    assert!(card.root().is_some());
    stage.next();
    assert!(card.root().is_none());
    assert_eq!(stage.player.step(10.6), None);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_exit_is_drawn_over_the_button_that_takes_its_place() {
    let source = EXIT.replace(
        "      text \"After\"",
        "          else:\n            button \"New\" press=next appearance=\"none\"\n      text \"After\"",
    );
    let mut stage = Stage::open(&source, "card", 2, true);
    let card = stage.widget();
    let parent = card.parent().unwrap();
    assert!(parent.last_child() == Some(card.clone()));
    stage.next();
    stage.at(10.);
    assert!(card.prev_sibling().is_some() && card.next_sibling().is_none());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_deleted_row_of_a_long_list_plays_and_leaves_the_focus_to_the_list() {
    let source = r##"keyframes leave:
  to opacity=0

component App:
  state gone = false
  action delete:
    gone = true
  view:
    list virtualized=true estimated-item-height=40 width=400 height=200:
      for n in range(80).filter(n => n > 0 || !gone) key=n:
        row height=40 -exact-exit-animation="leave 1s linear":
          button "Delete" testId=`delete${n}` press=delete
"##;
    let mut stage = Stage::open(source, "delete0", 1, true);
    let button = stage.widget();
    let port = button.ancestor(gtk4::ScrolledWindow::static_type());
    let before = button.compute_bounds(&stage.state.fixed);
    assert!(before.is_some() && stage.hits(30., 10.) && button.grab_focus());
    gtk4::prelude::GtkWindowExt::set_focus_visible(&stage.state.window, false);
    stage.next();
    stage.at(10.);
    stage.at(10.5);
    assert_eq!(button.compute_bounds(&stage.state.fixed), before);
    assert!((button.parent().unwrap().opacity() - 0.5).abs() < 0.01);
    assert!(!button.is_focus() && !stage.hits(30., 10.));
    assert!(port.is_some_and(|port| port.is_focus()));
    assert_eq!(stage.player.step(11.), None);
    assert!(button.root().is_none());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_only_the_outermost_of_two_exits_plays() {
    let around = r##"width=200 -exact-exit-animation="leave 2s linear":"##;
    let source = EXIT
        .replace("step < 2", "step == 0")
        .replace("width=200:", around);
    let mut stage = Stage::open(&source, "card", 1, true);
    let card = stage.widget();
    stage.next();
    stage.at(10.);
    stage.at(11.);
    // Halfway through the exit around it, the card moves with that box alone.
    stage.expect((0.8, [100., 70.], 100., 0xff0000ff));
    stage.at(12.);
    assert!(card.root().is_none());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_box_leaves_at_once_with_animations_off_or_with_its_page() {
    let settings = gtk4::Settings::default().unwrap();
    let mut stage = Stage::open(EXIT, "card", 1, true);
    stage.next();
    stage.at(10.);
    assert!(stage.widget().root().is_some());
    settings.set_gtk_enable_animations(false);
    assert!(stage.widget().root().is_none());
    let mut stage = Stage::open(EXIT, "card", 1, true);
    stage.next();
    assert!(stage.widget().root().is_none());
    settings.set_gtk_enable_animations(true);

    let routed = EXIT
        .replace(
            "component App:",
            "routes nav:\n  home \"/\":\n    done \"/done\"\n\ncomponent App:",
        )
        .replace("step = step + 1", "nav = push(nav, path(\"done\"))")
        .replace("step == 0", "top(nav).name == \"home\"")
        // Without it, the box stands on the page itself.
        .replace(" transition=\"opacity 1s\"", "");
    let mut stage = Stage::open(&routed, "card", 1, true);
    stage.next();
    assert!(stage.widget().root().is_none());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_exit_in_a_scroller_stays_on_top_and_adds_nothing_to_its_range() {
    // Out of the scroller's view, the box leaves at once.
    for (above, plays) in [(30, true), (70, false)] {
        let source = EXIT
            .replace(
                r##"column transition="opacity 1s" width=200:"##,
                &format!("scroll height=60 width=200:\n          view height={above}"),
            )
            .replace(
                "text \"Card\"\n",
                "text \"Card\"\n          button \"Last\" press=next height=80 opacity=0.9\n",
            );
        let mut stage = Stage::open(&source, "card", 1, true);
        let card = stage.widget();
        let port = card.ancestor(gtk4::ScrolledWindow::static_type());
        let port = port.and_downcast::<gtk4::ScrolledWindow>().unwrap();
        assert_eq!(port.vadjustment().upper(), f64::from(above) + 120.);
        assert!(card.next_sibling().is_some());
        stage.next();
        stage.at(10.);
        assert_eq!(card.root().is_some(), plays);
        assert!(card.next_sibling().is_none());
        assert_eq!(port.vadjustment().upper(), f64::from(above) + 80.);
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_arrow_keys_pass_over_a_tab_on_its_way_out() {
    let tab = |name: &str| format!("button \"{name}\" role=\"tab\" aria-selected=false press=next");
    let source = EXIT
        .replace(
            r##"column transition="opacity 1s" width=200:"##,
            &format!("row role=\"tablist\":\n          {}", tab("First")),
        )
        .replace(
            "testId=\"card\",",
            "testId=\"card\", role=\"tab\", aria-selected=false,",
        )
        .replace(
            "text \"Card\"\n",
            &format!("text \"Card\"\n          {}\n", tab("Last")),
        );
    let mut stage = Stage::open(&source, "card", 1, true);
    let row = stage.widget().parent().unwrap();
    stage.next();
    let (first, last) = (row.first_child().unwrap(), row.last_child().unwrap());
    assert!(last == stage.widget());
    let last = last.prev_sibling().unwrap();
    assert!(last.grab_focus());
    for keys in last.observe_controllers().iter::<glib::Object>().flatten() {
        if let Ok(keys) = keys.downcast::<gtk4::EventControllerKey>() {
            let none = gdk::ModifierType::empty();
            keys.emit_by_name::<bool>("key-pressed", &[&gdk::Key::Right, &0u32, &none]);
        }
    }
    assert!(first.is_focus());
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_exit_is_cut_off_by_its_scroller_while_the_next_row_moves_up() {
    let source = r##"keyframes leave:
  from opacity=1 translate="0 0"
  to opacity=0 translate="-200px 0"

component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column width=400 height=300:
      button "Toggle" testId="go" press=toggle height=40
      scroll width=200 height=150 margin-left=100:
        if shown:
          view testId="card" width=200 height=100 background-color="#ff0000" -exact-exit-animation="leave 1000ms linear both"
        button "Row" press=toggle width=200 height=40 appearance="none"
"##;
    let mut stage = Stage::open(source, "card", 1, true);
    // Left of the scroller, its left half, and its right half.
    let places = [(50, 110), (150, 110), (250, 110)];
    let (none, red) = ([0; 4], [0, 0, 255, 255]);
    assert_eq!(stage.pixels(places), [none, red, red]);
    stage.next();
    stage.at(10.);
    assert_eq!(stage.pixels(places), [none, red, red]);
    // The row has the box's place at once, and takes the press through the box.
    let row = stage.state.fixed.pick(250., 50., PickFlags::DEFAULT);
    let row = row.and_then(|w| w.ancestor(Button::static_type()));
    let bounds = row.unwrap().compute_bounds(&stage.state.fixed).unwrap();
    assert_eq!((bounds.x(), bounds.y()), (100., 40.));
    stage.at(10.5);
    let [outside, half, right] = stage.pixels(places);
    assert_eq!((outside, right), (none, none));
    assert!(
        (126..=129).contains(&half[2]) && half[2] == half[3],
        "{half:?}"
    );
    assert_eq!(stage.player.step(11.), None);
    stage.wait();
    assert_eq!(stage.pixels(places), [none; 3]);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_element_removed_ten_times_leaves_no_widget_behind() {
    fn count(w: &Widget) -> usize {
        let children = std::iter::successors(w.first_child(), Widget::next_sibling);
        1 + children.map(|w| count(&w)).sum::<usize>()
    }
    let source = EXIT.replace("step == 0", "step % 2 == 0");
    let source = source.replace("step < 2", "step < 99");
    // Each exit is over before the element returns, or the element takes its place.
    for pause in [2., 0.01] {
        let mut stage = Stage::open(&source, "card", 20, true);
        let page = stage.state.fixed.clone().upcast::<Widget>();
        let before = count(&page);
        let mut now = 10.;
        for _ in 0..10 {
            for _ in 0..2 {
                stage.next();
                stage.player.step(now);
                now += pause;
            }
        }
        assert_eq!(count(&page), before);
        assert_eq!(stage.player.step(now + 1.), None);
        assert_eq!(count(&page), before);
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn an_exit_does_not_outlive_a_plain_box_around_it() {
    // A plain box has no widget of its own. Both leave together.
    let row = "          if step == 0:\n";
    for around in ["column", "column role=\"listitem\""] {
        let inside = format!("{row}           {around}:\n            text \"Beside\"\n");
        let mut stage = Stage::open(&EXIT.replace(row, &inside), "card", 1, true);
        stage.next();
        assert!(stage.widget().root().is_none(), "{around}");
    }
    // The plain box leaves while the exit in it plays.
    let source = EXIT.replace(" transition=\"opacity 1s\"", "");
    let mut stage = Stage::open(&source, "card", 2, true);
    stage.next();
    stage.at(10.);
    assert!(stage.widget().root().is_some());
    stage.next();
    assert!(stage.widget().root().is_none());
    assert_eq!(stage.player.step(10.1), None);
}

fn until(stage: &Stage, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "the player never got there");
        stage.wait();
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_player_ticks_only_while_a_box_moves_in_a_shown_window() {
    let quick = CARD.replace("1s linear", "60ms linear");
    let mut stage = Stage::open(&quick, "card", 1, false);
    assert!(stage.player.idle());
    stage.next();
    assert!(stage.player.ticks());
    until(&stage, || stage.player.idle());
    stage.expect((1., [150., 40.], 200., 0x0000ffff));
    drop(stage);

    let source = KEYFRAMES.replace("COUNT", "infinite");
    let stage = Stage::open(&source, "spinner", 0, false);
    until(&stage, || stage.player.ticks());
    stage.state.window.set_visible(false);
    assert!(stage.player.idle());
    stage.state.window.present();
    assert!(stage.player.ticks());
    drop(stage);

    // A gone box runs the clock, and stops it when it is over.
    for exit in [
        "leave 60ms",
        "leave 0s",
        "leave 60ms steps(1, start) both",
        "pause 60ms",
    ] {
        let source = EXIT.replace("leave 1s linear", exit);
        let source = format!("keyframes pause:\n  to\n\n{source}");
        let mut stage = Stage::open(&source, "card", 1, false);
        stage.next();
        assert!(stage.player.ticks(), "{exit}");
        until(&stage, || stage.player.idle());
        assert!(stage.widget().root().is_none(), "{exit}");
    }

    // Between two steps the player sleeps on a timer.
    let source = KEYFRAMES.replace("linear COUNT", "steps(2) 600s infinite");
    let stage = Stage::open(&source, "spinner", 0, false);
    until(&stage, || !stage.player.ticks());
    assert!(!stage.player.idle());
    let list =
        r#"transform=(open ? "skewX(40deg)" : "none"), transition="transform 600s steps(2)""#;
    let keyframes = r#"animation="sway 600s steps(2) infinite""#;
    for (motion, presses) in [(keyframes, 0), (list, 1)] {
        let source = AWNING.replace("MOTION", motion);
        let mut stage = Stage::open(&source, "card", presses, false);
        if presses == 1 {
            assert!(stage.player.idle());
            stage.next();
            assert!(stage.player.ticks());
        }
        until(&stage, || !stage.player.ticks());
        assert!(!stage.player.idle(), "{motion}");
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_box_scaled_to_nothing_takes_no_press() {
    let source = CARD.replace("\"2 1\"", "\"0 0\"");
    let mut stage = Stage::open(&source, "card", 1, true);
    stage.next();
    stage.at(10.);
    stage.at(11.);
    assert!(!stage.hits(150., 40.) && !stage.hits(5., 5.));
}

const INK: &str = r##"keyframes glow:
  from color="#0000ff"
  to color="#ff0000"

component App:
  state open = false
  action toggle:
    open = !open
  view:
    column width=400 height=300:
      button "Go" testId="go" press=toggle
      text testId="label" font-size=60 color=(open ? "#ffffff" : "#000000") transition="color 1s linear":
        text "MMM"
"##;

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_text_color_passes_through_the_colors_between() {
    let settings = gtk4::Settings::default().unwrap();
    let mut stage = Stage::open(INK, "label", 1, true);
    assert_eq!(stage.ink(), 0x000000ff);
    stage.next();
    for (now, ink) in [
        (10., 0x000000ff),
        (10.25, 0x404040ff),
        (10.5, 0x808080ff),
        (11., 0xffffffff),
    ] {
        stage.at(now);
        assert_eq!(stage.ink(), ink, "{now}");
    }
    assert_eq!(stage.player.step(11.), None);
    drop(stage);

    // A text without a color starts from the one that it takes from the box around it.
    let bare = INK
        .replace("  from color=\"#0000ff\"\n", "")
        .replace("color=(open ? \"#ffffff\" : \"#000000\") ", "")
        .replace("transition=\"color 1s", "animation=\"glow 1s");
    let stage = Stage::open(&bare, "label", 0, true);
    let rest = stage.ink().to_be_bytes();
    stage.at(5.);
    assert_eq!(stage.ink().to_be_bytes(), rest);
    stage.at(5.5);
    // The theme's own text can be black.
    let half = [(rest[0] as i32 + 0xff) / 2, rest[1] as i32 / 2];
    let [red, green, ..] = stage.ink().to_be_bytes().map(i32::from);
    assert!(
        red.abs_diff(half[0]) <= 1 && green.abs_diff(half[1]) <= 1,
        "{red:x} {green:x} for {half:x?}"
    );
    drop(stage);

    let glow = INK.replace(
        "transition=\"color 1s linear\"",
        "animation=\"glow 1s linear both\"",
    );
    let stage = Stage::open(&glow, "label", 0, true);
    for (now, ink) in [(5., 0x0000ffff), (5.5, 0x800080ff), (6., 0xff0000ff)] {
        stage.at(now);
        assert_eq!(stage.ink(), ink, "{now}");
    }
    drop(stage);

    settings.set_gtk_enable_animations(false);
    let mut stage = Stage::open(INK, "label", 1, true);
    stage.next();
    stage.wait();
    assert_eq!(stage.ink(), 0xffffffff);
    settings.set_gtk_enable_animations(true);
}

#[test]
fn seeded_run_with_its_own_color_keeps_it_while_the_text_changes() {
    // The text itself goes from black to white, so it passes the color of each run.
    let source = INK.replace(
        "text \"MMM\"",
        "text \"M\"\n        text color=\"#000000\":\n          text \"M\"\n        text \"M\" color=\"#ffffff\"\n        text \"M\" color=\"inherit\"",
    );
    let host = boot(&source);
    let label = target(&host, "label");
    let go = Action::Press(target(&host, "go"));
    let actions = [Action::Presented(1), go, Action::End];
    let frames = replies_with::<true>(host, actions, Options::default());
    assert_eq!(frames.len(), 2);
    for frame in frames {
        let c = frame.controls.iter().find(|c| c.target == label);
        let inks: Vec<_> = c.unwrap().runs.iter().map(|run| run.ink).collect();
        assert_eq!(inks, [None, Some(0x000000ff), Some(0xffffffff), None]);
    }
}

#[test]
fn seeded_reduced_motion_reaches_a_style_rule_and_the_viewport() {
    let source = r#"style Fade:
  opacity=0.25
  @media (prefers-reduced-motion: reduce):
    opacity=0.75

type Media = {
  prefersReducedMotion: bool,
}

component App:
  resource media = exactViewport() as shape Media
  view:
    view class=Fade testId="box" width=(media.prefersReducedMotion ? 20 : 10) height=10 transition="opacity 1s":
      text "Fade"
"#;
    let host = boot(source);
    let target = target(&host, "box");
    let system = |reduced| {
        Action::Appearance(appearance::System {
            reduced,
            ..Default::default()
        })
    };
    let actions = [
        Action::Presented(1),
        system(true),
        Action::Presented(2),
        system(false),
        Action::End,
    ];
    let frames = replies_with::<true>(host, actions, Options::default());
    let shown = |f: &Frame| {
        let c = f.controls.iter().find(|c| c.target == target).unwrap();
        (c.meta.opacity, c.rect.w)
    };
    assert_eq!(
        frames.iter().map(shown).collect::<Vec<_>>(),
        [(0.25, 10), (0.75, 20), (0.25, 10)]
    );
}

#[test]
fn seeded_a_device_that_leaves_takes_its_pointer_along() {
    use exact_plan::pointers::{FINGER, MOUSE};
    let source = r#"type Pointers = { pointer: string, hover: string, anyPointer: string[], anyHover: string }

component App:
  resource at = exactViewport() as shape Pointers
  view:
    text `${at.pointer} ${at.hover} ${at.anyPointer.join(",")} ${at.anyHover}` testId="at"
"#;
    let host = boot(source);
    let target = target(&host, "at");
    let system = |pointers| {
        Action::Appearance(appearance::System {
            pointers,
            ..Default::default()
        })
    };
    let actions = [
        Action::Presented(1),
        system(FINGER),
        Action::Presented(2),
        system(FINGER | MOUSE),
        Action::Presented(3),
        system(FINGER),
        Action::Presented(4),
        system(MOUSE),
        Action::End,
    ];
    let frames = replies_with::<true>(host, actions, Options::default());
    let shown = |f: &Frame| {
        let c = f.controls.iter().find(|c| c.target == target).unwrap();
        c.name.clone()
    };
    assert_eq!(
        frames.iter().map(shown).collect::<Vec<_>>(),
        [
            "fine hover fine hover",
            "coarse none coarse none",
            "fine hover coarse,fine hover",
            "coarse none coarse none",
            "fine hover fine hover"
        ]
    );
}

#[test]
fn seeded_label_of_a_native_button_keeps_a_widget_to_fade() {
    let source = r#"component App:
  state open = false
  action toggle:
    open = !open
  view:
    column:
      button testId="go" press=toggle:
        text "Fade" testId="label" opacity=(open ? 1 : 0.5) transition="opacity 1s"
"#;
    let host = boot(source);
    let label = target(&host, "label");
    let frames = replies_with::<true>(host, [Action::End], Options::default());
    let c = frames[0].controls.iter().find(|c| c.target == label);
    assert!(c.is_some_and(|c| c.motion.is_some() && !c.passive));
}

#[test]
fn seeded_change_between_two_lists_with_steps_reaches_the_player() {
    let list = r#"(busy ? "turn 1s linear COUNT" : "none")"#;
    let steps = r#"(busy ? "turn 2s steps(4) infinite" : "turn 1s steps(4) infinite")"#;
    let host = boot(&KEYFRAMES.replace(list, steps));
    let press = Action::Press(target(&host, "go"));
    let spinner = target(&host, "spinner");
    let actions = [Action::Presented(1), press, Action::End];
    let frames = replies_with::<true>(host, actions, Options::default());
    assert_eq!(frames.len(), 2);
    let [slow, quick] = [0, 1].map(|n: usize| {
        let mut controls = frames[n].controls.iter();
        let spinner = controls.find(|c| c.target == spinner).unwrap();
        spinner.motion.clone()
    });
    assert!(slow != quick);
}

#[test]
fn seeded_page_without_state_plays_and_its_ground_keeps_no_copy() {
    let source = r##"component App:
  view:
    column width=400 height=300:
      box width=40 height=40 background-color="#20a040" transition="translate 1s":
        box width=10 height=10 background-color="#ff0000"
"##;
    let frames = replies_with::<true>(boot(source), [Action::End], Options::default());
    let quads: Vec<_> = match frames[0].background.as_ref().unwrap() {
        Background::Fills(quads) => quads.iter().map(|q| q.rgba).collect(),
        // One word is one colour for the whole page.
        Background::Pixels(bytes) => vec![0; bytes.len() / 4],
    };
    assert_eq!(quads.len(), 1, "{quads:x?}");
    // A page without state still says what its boxes play.
    assert!(frames[0].controls.iter().any(|c| c.motion.is_some()));
}
