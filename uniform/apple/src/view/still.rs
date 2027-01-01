//! A picture of a part of the page.
use super::*;
use exact_gpu_metal::LayerMemory;
use std::time::{Duration, Instant};

/// How long it waits for the pictures in it.
const WAIT: Duration = Duration::from_secs(1);

impl View {
    /// Draws a node and what is in it by themselves, over nothing and in sRGB. Unless `whole`, the parts in
    /// it are left out, as the views that show them have what they draw.
    pub fn still(
        &mut self,
        top: u32,
        size: Size,
        scale: f32,
        scheme: Scheme,
        whole: bool,
    ) -> Option<LayerMemory> {
        // Another element can have its number.
        if self.gone.contains(&top) {
            return None;
        }
        let (x, y, ..) = self.scene.window_frame(top)?;
        let apart = self.surfaces.keys();
        let apart = apart.filter(|other| !whole && **other != top);
        let apart: Vec<u32> = apart.copied().collect();
        let varied = self.varied();
        let part = Part {
            top: Some(top),
            apart: &apart,
            varied: &varied,
            ..Part::default()
        };
        let mut read = match self.read(part) {
            Ok(read) => read,
            Err(why) => {
                self.say(why);
                return None;
            }
        };
        self.mark(&mut read, scheme);
        let idle = self.surfaces[&PAGE].idle;
        let (page, refused) = self.page(&read, [-x, -y], scheme, scale, idle);
        refused.into_iter().for_each(|why| self.say(why));
        let mut tiles = self.spare.pop().unwrap_or_else(|| self.gpu.tiles());
        let now = CACurrentMediaTime();
        let shown = tiles.show(&page.turned(|look| self.by(look, now)));
        let by = self.scrollers.iter();
        let by: HashMap<u32, [i32; 2]> = by.map(|(node, it)| (*node, it.offset(scale))).collect();
        let scrolled = |node: u32| by.get(&node).copied().unwrap_or_default();
        let (mut asked, begun) = (HashSet::new(), Instant::now());
        let all = [0, 0, size.width as i32, size.height as i32];
        let mut wanted = tiles.wanted(size, [0; 2], all, scrolled);
        while !wanted.is_empty() && begun.elapsed() < WAIT {
            asked.extend(&wanted);
            self.workers.ask(wanted);
            std::thread::sleep(Duration::from_millis(1));
            self.give(usize::MAX, Some((&mut tiles, &mut asked)));
            wanted = tiles.wanted(size, [0; 2], all, scrolled);
        }
        let gpu = &mut self.gpu;
        let still = match wanted.is_empty() && shown.is_ok() {
            true => gpu.still(size, |target| tiles.still(target, size, scrolled)),
            false => None,
        };
        gpu.end(&tiles.clear());
        gpu.submit(tiles.forget().commands);
        gpu.take_back(tiles.returned());
        tiles.trim();
        self.spare.push(tiles);
        shown.unwrap_or_else(|why| self.say(why));
        still
    }
}

/// It waits for the picture's pixels, which no page has asked for.
#[cfg(all(test, target_os = "macos", exact_canvas_images))]
#[test]
fn an_element_by_itself_has_the_picture_in_it() {
    use exact_scene::{ImageSource, Item, Kind, Node, Producer, Side, Tables};
    let node = |node, kind: Kind, y, children| Item {
        node: Node {
            node,
            generation: 1,
            kind: kind as u32,
            y,
            width: 40.,
            height: 20.,
            ..Default::default()
        },
        children,
    };
    let mut scene = Tables::default();
    scene.roots.push(1);
    let around = node(1, Kind::Box, 30., vec![2]);
    scene
        .items
        .extend([around, node(2, Kind::Image, 5., vec![])]);
    let source = ImageSource {
        node: 2,
        ..Default::default()
    };
    ImageSource::of_mut(&mut scene.sides).insert(2, (source, "photo".into()));
    let press = PressFeedback {
        node: 2,
        flags: press_flag::HAS_OPACITY,
        opacity: 0.,
        ..Default::default()
    };
    PressFeedback::of_mut(&mut scene.sides).insert(2, (press, String::new()));
    let mut view = View::open(CALayer::new()).unwrap();
    let scene = Producer::new(1, 1).unwrap().next(scene).unwrap().unwrap();
    view.apply(&scene).unwrap();
    view.picture("photo", tests::white(10));
    let (width, height) = (120, 60);
    let size = Size { width, height };
    let still = |view: &mut View| view.still(1, size, 3., Scheme::Light, false).unwrap();
    let picture = still(&mut view);
    let pixels = picture.pixels();
    let rows = pixels.chunks_exact(width as usize * 4);
    let clear = rows.take_while(|row| row.iter().all(|part| *part == 0));
    assert_eq!(clear.count(), 15);
    assert!(
        pixels[15 * width as usize * 4..]
            .iter()
            .all(|part| *part == 255)
    );

    // The picture fades out over a long time, and has gone half of the way.
    let linear = TimingFunction::Easing(Easing::Linear);
    let timing = Transition {
        delay: -500.,
        ..Transition::new(TransitionProperty::All, 1000., linear)
    };
    let look = view.looks[0];
    view.courses
        .turn(&look, true, Some(timing), CACurrentMediaTime());
    let last = *still(&mut view).pixels().last().unwrap();
    assert!((126..=129).contains(&last), "{last}");
}
