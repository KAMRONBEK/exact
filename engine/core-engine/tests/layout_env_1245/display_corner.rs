//! `env(-exact-display-corner-radius)`: the host reports one number, and a fallback applies
//! until it does.
use super::*;
use std::collections::BTreeSet;

struct Shown {
    engine: CoreEngine,
    scene: Snapshot,
}

impl Shown {
    fn open(boxes: &str) -> Self {
        let plan = compile(&format!(
            "component App\n  view\n    column width=300\n{boxes}"
        ));
        let engine = CoreEngine::new(&plan, 1, host(sample_at(390., 844.).viewport())).unwrap();
        let mut shown = Self {
            engine,
            scene: Snapshot::default(),
        };
        shown.engine.open("/").unwrap();
        shown.sync();
        shown
    }

    /// Take the revision and return the nodes it paints again.
    fn sync(&mut self) -> BTreeSet<u32> {
        let before = self.scene.clone();
        sync_snapshot(&mut self.engine, &mut self.scene);
        let paint = |scene: &Snapshot, id| scene.row::<exact_scene::Paint>(id).map(|(p, _)| *p);
        let tables = self.scene.tables();
        let ids = tables.items.iter().map(|item| item.node.node);
        ids.filter(|id| paint(&before, *id) != paint(&self.scene, *id))
            .collect()
    }

    fn report(&mut self, radius: Option<f32>) -> BTreeSet<u32> {
        assert_eq!(self.engine.set_display_corner(radius), Verdict::Accepted);
        self.sync()
    }

    fn node(&mut self, id: &str) -> u32 {
        node_id(&mut self.engine, id)
    }

    fn corners(&mut self, id: &str) -> [[f32; 2]; 4] {
        let node = self.node(id);
        let paint = self.scene.row::<exact_scene::Paint>(node);
        paint.map_or([[0.; 2]; 4], |(p, _)| {
            [
                [p.top_left_x, p.top_left_y],
                [p.top_right_x, p.top_right_y],
                [p.bottom_right_x, p.bottom_right_y],
                [p.bottom_left_x, p.bottom_left_y],
            ]
        })
    }
}

fn card(style: &str) -> String {
    format!("      view width=200 height=200 background-color=\"red\" testId=\"card\" {style}\n")
}

#[test]
fn a_corner_takes_the_fallback_until_the_host_reports_a_radius() {
    // The radius without a report, at 48 points and at 10.
    for (radius, [without, at_48, at_10]) in [
        ("env(-exact-display-corner-radius, 7px)", [7., 48., 10.]),
        ("env(-exact-display-corner-radius, 0px)", [0., 48., 10.]),
        ("env(-exact-display-corner-radius, 0)", [0., 48., 10.]),
        ("env(-exact-display-corner-radius, 25%)", [50., 48., 10.]),
        ("env(-exact-display-corner-radius, 1e38%)", [2e38, 48., 10.]),
        (
            "env(-exact-display-corner-radius, 3e38%)",
            [f32::MAX, 48., 10.],
        ),
        ("env(-exact-display-corner-radius)", [0., 48., 10.]),
        (
            "max(12px, env(-exact-display-corner-radius, 7px))",
            [12., 48., 12.],
        ),
        (
            "calc(env(-exact-display-corner-radius, 7px) - 8px)",
            [0., 40., 2.],
        ),
        (
            "calc(env(-exact-display-corner-radius, 7px) / 2)",
            [3.5, 24., 5.],
        ),
        (
            "calc(20px - env(-exact-display-corner-radius, 7px))",
            [13., 0., 10.],
        ),
        (
            "max(12px, env(-exact-display-corner-radius, 16px) - 8px)",
            [12., 40., 12.],
        ),
        (
            "calc(max(12px, env(-exact-display-corner-radius, 7px)) + 1px)",
            [13., 49., 13.],
        ),
    ] {
        let mut shown = Shown::open(&card(&format!("border-radius=\"{radius}\"")));
        assert_eq!(shown.corners("card"), [[without; 2]; 4], "{radius}");
        shown.report(Some(48.));
        assert_eq!(shown.corners("card"), [[at_48; 2]; 4], "{radius}");
        shown.report(Some(10.));
        assert_eq!(shown.corners("card"), [[at_10; 2]; 4], "{radius}");
        // A host that no longer names a corner brings the fallback back.
        shown.report(None);
        assert_eq!(shown.corners("card"), [[without; 2]; 4], "{radius}");
    }
}

#[test]
fn each_corner_reads_the_radius_for_itself() {
    let mut shown = Shown::open(&card(
        r#"border-radius="3px" border-top-right-radius="env(-exact-display-corner-radius, 5px)" border-bottom-left-radius="max(20px, env(-exact-display-corner-radius, 0px))""#,
    ));
    assert_eq!(shown.corners("card"), [[3.; 2], [5.; 2], [3.; 2], [20.; 2]]);
    shown.report(Some(48.));
    assert_eq!(
        shown.corners("card"),
        [[3.; 2], [48.; 2], [3.; 2], [48.; 2]]
    );
}

#[test]
fn a_change_paints_only_the_boxes_that_read_the_radius() {
    let mut shown = Shown::open(
        r#"      view width=100 height=100 background-color="red" border-radius="env(-exact-display-corner-radius, 0px)" testId="reader"
      view width=100 height=100 background-color="blue" border-radius=6 testId="plain"
      view width=100 height=100 background-color="green" border-radius="max(40px, env(-exact-display-corner-radius, 0px))" testId="wide"
"#,
    );
    let (reader, wide) = (shown.node("reader"), shown.node("wide"));
    assert_eq!(shown.report(Some(30.)), [reader].into());
    assert_eq!(shown.report(Some(50.)), [reader, wide].into());
    assert_eq!(shown.engine.set_display_corner(Some(50.)), Verdict::Idle);
    assert!(shown.sync().is_empty());
    // The radius is no part of a window sample, so a resize keeps it.
    let turned = sample_at(844., 390.);
    assert_eq!(shown.engine.resize_with_sample(turned), Verdict::Accepted);
    shown.sync();
    assert_eq!(shown.corners("reader"), [[50.; 2]; 4]);
    for refused in [-1., f32::NAN, f32::INFINITY] {
        let verdict = shown.engine.set_display_corner(Some(refused));
        assert_eq!(verdict, Verdict::AppRefused, "{refused}");
    }
    assert!(shown.sync().is_empty());
}

#[test]
fn a_box_in_the_corner_of_the_display_can_follow_it() {
    let mut shown = Shown::open(
        r#"      view width=200 padding=8 background-color="white" border-radius="env(-exact-display-corner-radius, 12px)"
        view width=200 height=200 background-color="red" border-radius="-exact-concentric" testId="inner"
"#,
    );
    assert_eq!(shown.corners("inner"), [[4.; 2]; 4]);
    shown.report(Some(48.));
    assert_eq!(shown.corners("inner"), [[40.; 2]; 4]);
}

#[test]
fn a_radius_reported_before_the_app_opens_is_in_its_first_frame() {
    let plan = compile(&format!(
        "component App\n  view\n    column width=300\n{}",
        card(r#"border-radius="env(-exact-display-corner-radius, 7px)""#)
    ));
    let mut engine = CoreEngine::new(&plan, 1, host(sample_at(390., 844.).viewport())).unwrap();
    assert_eq!(engine.set_display_corner(Some(48.)), Verdict::Accepted);
    engine.open("/").unwrap();
    let mut shown = Shown {
        engine,
        scene: Snapshot::default(),
    };
    shown.sync();
    assert_eq!(shown.corners("card"), [[48.; 2]; 4]);
}

#[test]
fn a_length_reads_the_radius_as_a_corner_does() {
    let mut shown = Shown::open(
        r#"      view testId="card" height=20 width="calc(env(-exact-display-corner-radius, 7px) + 1px)"
      view testId="half" height=20 width="env(-exact-display-corner-radius, 50%)"
"#,
    );
    let mut widths = |radius| {
        if shown.engine.set_display_corner(radius) == Verdict::Accepted {
            shown.sync();
        }
        ["card", "half"].map(|id| node_frame(&mut shown.engine, &shown.scene, id).2)
    };
    assert_eq!(widths(None), [8., 150.]);
    assert_eq!(widths(Some(48.)), [49., 48.]);
    assert_eq!(widths(None), [8., 150.]);
}

#[test]
fn an_app_that_does_not_read_the_radius_publishes_nothing() {
    let mut shown = Shown::open(&card("border-radius=6"));
    assert!(shown.report(Some(48.)).is_empty());
}

/// A native button without a fill has its radius in its face and no paint row.
#[cfg(exact_native)]
#[test]
fn a_native_button_follows_the_radius_back_and_stays_still_otherwise() {
    use exact_scene::ButtonFace;
    let mut shown = Shown::open(
        r#"      button appearance="auto" width=100 height=40 border-radius="env(-exact-display-corner-radius, 0px)" testId="plain"
        text "Plain"
      button appearance="auto" width=100 height=40 border-radius="env(-exact-display-corner-radius, 25%)" testId="wide"
        text "Wide"
      view width="calc(env(safe-area-inset-top) + 10px)" height=10 testId="other"
"#,
    );
    let buttons = ["plain", "wide"].map(|id| shown.node(id));
    let radii = |shown: &Shown| {
        buttons.map(|id| shown.scene.row::<ButtonFace>(id).unwrap().0.corner_radius)
    };
    assert_eq!(radii(&shown), [0., 25.]);
    for radius in [Some(48.), None, Some(10.), Some(0.), None] {
        shown.report(radius);
        let expected = radius.map_or([0., 25.], |n| [n; 2]);
        assert_eq!(radii(&shown), expected, "{radius:?}");
        // A change of another box leaves both buttons out of the revision.
        for top in [20., 0.] {
            let mut sample = sample_at(390., 844.);
            sample.safe_area.top = top;
            assert_eq!(shown.engine.resize_with_sample(sample), Verdict::Accepted);
            let revision = shown.engine.take_revision().unwrap().unwrap();
            let header = &revision.header;
            let ack = Acknowledgement::new(header.session, header.revision, header.generation);
            shown.scene.apply(&revision).unwrap();
            assert_eq!(shown.engine.acknowledge(ack), Verdict::Accepted);
            let sent = revision.nodes.iter().map(|node| node.node);
            assert!(sent.clone().count() > 0);
            assert!(sent.clone().all(|id| !buttons.contains(&id)), "{radius:?}");
        }
    }
}

#[test]
fn a_floating_panel_follows_only_the_near_window_corners() {
    let plan = compile(
        r#"component App:
  state gap = 8
  action move:
    gap = 96 - gap
  view:
    column viewport-fit="cover" height="100%":
      button "Move" press=move testId="move"
      view position="absolute" left=8 right=8 bottom=gap height=120 backgroundMaterial="glass" overflow="hidden" border-radius="max(24px, -exact-concentric)" testId="panel":
        view height=120 border-radius="-exact-concentric" background-color="red" testId="inside"
"#,
    );
    let mut engine = CoreEngine::new(&plan, 1, host(sample_at(390., 844.).viewport())).unwrap();
    engine.open("/").unwrap();
    let mut shown = Shown {
        engine,
        scene: Snapshot::default(),
    };
    shown.sync();
    let minimum = [[24.; 2]; 4];
    assert_eq!(shown.corners("panel"), minimum);
    let frame = [0., 0., 390., 844.];
    let radii = [0., 0., 52., 48.];
    assert_eq!(
        shown.engine.set_window_corners(frame, radii),
        Verdict::Accepted
    );
    shown.sync();
    let edge = [[24.; 2], [24.; 2], [44.; 2], [40.; 2]];
    assert_eq!(shown.corners("panel"), edge);
    assert_eq!(shown.engine.set_window_corners(frame, radii), Verdict::Idle);
    assert_eq!(
        shown.engine.set_window_corners(frame, [f32::NAN; 4]),
        Verdict::AppRefused
    );
    let node = shown.node("move");
    for corners in [minimum, edge] {
        assert_eq!(
            shown.engine.post(exact_engine_api::Event::Press { node }),
            Verdict::Queued
        );
        assert_eq!(shown.engine.run(), Verdict::Accepted);
        shown.sync();
        for id in ["panel", "inside"] {
            let frame = node_frame(&mut shown.engine, &shown.scene, id);
            assert_eq!(shown.corners(id), corners, "{id} {frame:?}");
        }
    }
    // A change in the window alone can leave just one corner near the panel.
    assert_eq!(
        shown.engine.set_window_corners([0., 0., 600., 844.], radii),
        Verdict::Accepted
    );
    shown.sync();
    assert_eq!(
        shown.corners("panel"),
        [[24.; 2], [24.; 2], [24.; 2], [40.; 2]]
    );
}

#[test]
fn a_viewport_radius_repaints_a_fixed_box_on_resize() {
    let plan = compile(
        r#"component App
  view
    box width=200 height=100 background-color="red" testId="card" border-radius="max(2vw, 3px)" border-top-right-radius="2vw"
"#,
    );
    let mut shown = Shown {
        engine: CoreEngine::new(&plan, 1, host(sample_at(400., 800.).viewport())).unwrap(),
        scene: Snapshot::default(),
    };
    shown.engine.open("/").unwrap();
    shown.sync();
    assert_eq!(shown.corners("card"), [[8.; 2]; 4]);

    // Stay in one width class so a route change cannot trigger the repaint.
    let next = sample_at(500., 800.).viewport();
    assert_eq!(shown.engine.resize(next), Verdict::Accepted);
    assert_eq!(shown.sync(), [shown.node("card")].into());
    assert_eq!(shown.corners("card"), [[10.; 2]; 4]);
    let original = sample_at(400., 800.);
    assert_eq!(shown.engine.resize_with_sample(original), Verdict::Accepted);
    assert_eq!(shown.sync(), [shown.node("card")].into());
    assert_eq!(shown.corners("card"), [[8.; 2]; 4]);
    assert_eq!(shown.engine.resize(original.viewport()), Verdict::Accepted);
    assert!(shown.engine.take_revision().unwrap().is_none());
}
