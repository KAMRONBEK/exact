//! The colours of Android's palette, which the host gives and the engine's library reads.
use exact_scene::Snapshot;

/// The words of a palette, as the host has them.
pub type Words = [i32; 24];

#[cfg(all(target_os = "android", exact_dynamic_colours))]
unsafe extern "C" {
    fn exact_uniform_colour(
        palette: *const Words,
        role: u32,
        dark: bool,
        accent: *const u32,
    ) -> u32;
}

/// The light and the dark form of a colour of the platform's for a node, by its number.
pub fn of(scene: &Snapshot, palette: Option<&Words>, node: u32, role: u32) -> Option<[u32; 2]> {
    let accent = accent(scene, node);
    let form = |dark| {
        read(
            palette?,
            role,
            dark,
            accent.map(|both| both[usize::from(dark)]),
        )
    };
    Some([form(false)?, form(true)?])
}

#[cfg(not(exact_no_scene_colours))]
const FIELD: u32 = exact_scene::ColourRole::Field as u32;
// `read` gives no colour in an app without these.
#[cfg(exact_no_scene_colours)]
const FIELD: u32 = 0;

/// What the host fills a picker with that names no background, in its light and its dark form.
pub fn picker(scene: &Snapshot, palette: Option<&Words>) -> [u32; 2] {
    of(scene, palette, 0, FIELD).unwrap_or([0xf1f5_f9ff, 0x1e29_3bff])
}

#[cfg(all(target_os = "android", exact_dynamic_colours))]
fn read(palette: &Words, role: u32, dark: bool, accent: Option<u32>) -> Option<u32> {
    let accent = accent.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
    // SAFETY: The engine's library keeps neither. As a link dependency it stays loaded.
    let colour = unsafe { exact_uniform_colour(palette, role, dark, accent) };
    (colour != 0).then_some(colour)
}

// A scene without the switch has no such colour.
#[cfg(not(all(target_os = "android", exact_dynamic_colours)))]
fn read(_: &Words, _: u32, _: bool, _: Option<u32>) -> Option<u32> {
    None
}

/// The nearest `accent-color` around a node, or its own.
#[cfg(exact_scene_admission)]
fn accent(scene: &Snapshot, node: u32) -> Option<[u32; 2]> {
    // The numbers of `ScopeAccent`.
    const INHERIT: u32 = 0;
    const RGBA: u32 = 2;
    let around = std::iter::successors(Some(node), |&node| scene.parent(node));
    let mut rows = around.filter_map(|node| scene.row::<exact_scene::ColourScope>(node));
    let (row, _) = rows.find(|(row, _)| row.accent != INHERIT)?;
    (row.accent == RGBA).then_some([row.light, row.dark])
}

#[cfg(not(exact_scene_admission))]
fn accent(_: &Snapshot, _: u32) -> Option<[u32; 2]> {
    None
}

#[cfg(all(test, exact_scene_admission))]
#[test]
fn the_nearest_accent_counts_and_auto_ends_it() {
    use exact_scene::{ColourScope, Item, Node, Producer, Side, Tables};
    let mut tables = Tables::default();
    tables.roots.push(1);
    // Each is in the one before.
    for node in 1..=4 {
        tables.items.push(Item {
            node: Node {
                node,
                generation: 1,
                ..Node::default()
            },
            children: (node < 4).then_some(node + 1).into_iter().collect(),
        });
    }
    // The app's own colour is on the second, the third only has a scheme, and the last has `auto`.
    for (node, accent, scheme) in [(2, 2, 0), (3, 0, 1), (4, 1, 0)] {
        let row = ColourScope {
            node,
            accent,
            scheme,
            light: 0x1122_33ff,
            dark: 0x4455_66ff,
            ..ColourScope::default()
        };
        ColourScope::of_mut(&mut tables.sides).insert(node.into(), (row, String::new()));
    }
    let mut producer = Producer::new(1, 1).unwrap();
    let whole = producer.next(tables).unwrap().unwrap();
    let mut scene = Snapshot::default();
    scene.apply(&whole).unwrap();
    let own = Some([0x1122_33ff, 0x4455_66ff]);
    let seen = [1, 2, 3, 4].map(|node| accent(&scene, node));
    assert_eq!(seen, [None, own, own, None]);
}
