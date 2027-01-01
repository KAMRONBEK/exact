use super::*;

#[path = "../../../../vector/tests/loops/desktop.rs"]
mod chart;
#[path = "../../../../vector/tests/dashes/desktop.rs"]
mod desktop;

pub(in crate::desktop) fn catalogue(plan: &exact_plan::Plan) -> Catalogue {
    let (drawings, refusals) =
        exact_vector::lower::lower_catalogue(plan, None, exact_vector::Catalogue::Desktop);
    assert!(refusals.is_empty(), "{refusals:?}");
    let read = |d: &exact_vector::lower::Lowered| Drawing::read(&d.encode().unwrap()).unwrap();
    let catalogue = drawings.iter().map(|d| (d.site, Arc::new(read(d))));
    catalogue.collect()
}

pub(in crate::desktop) fn open(source: &str) -> (crate::Host, Catalogue) {
    let plan = contract::compile(source).unwrap();
    let catalogue = catalogue(&plan);
    let mut host = crate::Host::boot(plan, "/", (), (), (300, 400)).unwrap();
    host.frame().unwrap();
    (host, catalogue)
}

fn graphics(host: &crate::Host, catalogue: &Catalogue) -> HashMap<u32, Graphic> {
    let rows = &host.media.as_deref().unwrap().drawings;
    let palettes = host.palette().each(host.snapshot(), host.companion());
    resolve(host.snapshot(), catalogue, rows, palettes).unwrap()
}

/// The bytes of the one drawing in a window, on white.
fn page(host: &crate::Host, catalogue: &Catalogue, (width, height): (i32, i32)) -> Vec<u8> {
    let graphics = graphics(host, catalogue);
    let graphic = graphics.values().next().unwrap();
    let mut page = cairo::ImageSurface::create(cairo::Format::ARgb32, width, height).unwrap();
    let cr = cairo::Context::new(&page).unwrap();
    cr.set_source_rgb(1., 1., 1.);
    cr.paint().unwrap();
    graphic
        .draw(&cr, width.into(), height.into(), false, gdk::RGBA::BLACK)
        .unwrap();
    drop(cr);
    assert_eq!(page.stride(), width * 4);
    let pixels = page.data().unwrap().to_vec();
    pixels
}

#[test]
fn bound_shapes_and_their_dashes_agree_with_the_browser() {
    desktop::agrees_with_the_browser(|source| {
        let (host, catalogue) = open(source);
        let size = (desktop::SIZE.0 as i32, desktop::SIZE.1 as i32);
        let blue = usize::from(cfg!(target_endian = "big")) * 3;
        let pixels = page(&host, &catalogue, size);
        pixels.iter().skip(blue).step_by(4).copied().collect()
    });
}

#[test]
fn a_loop_paints_the_items_it_has_now_and_no_others() {
    let (mut host, catalogue) = open(&chart::app());
    let mut before = Vec::new();
    for (i, still) in chart::stills().iter().enumerate() {
        if i > 0 {
            host.press(host.find(&format!("show{i}")).unwrap()).unwrap();
            host.frame().unwrap();
        }
        let shown = page(&host, &catalogue, (240, 160));
        let (still, drawing) = open(still);
        assert!(shown == page(&still, &drawing, (240, 160)), "state {i}");
        assert!(shown != before, "each state differs from the one before");
        before = shown;
    }
}

#[test]
fn a_drawing_takes_the_system_colours_around_it() {
    let (host, catalogue) = open(
        r##"component App:
  state picked = true
  view:
    column:
      column color=(picked ? "SelectedItemText" : "#112233"):
        svg testId="selected" width=24 height=24 viewBox="0 0 24 24" fill="none" stroke="currentColor":
          path d="M4 6h16"
      column accent-color="#8844cc" color=(picked ? "AccentColor" : "#112233"):
        svg testId="accent" width=24 height=24 viewBox="0 0 24 24" fill="currentColor":
          path d="M4 6h16v4z"
"##,
    );
    let graphics = graphics(&host, &catalogue);
    let inks = |id: &str| {
        let graphic = &graphics[&host.find(id).unwrap()];
        let shape = graphic.record.nodes[0].shape.as_ref().unwrap();
        [shape.fill, shape.stroke].map(|paint| {
            let ink = |dark| graphic.source(paint, dark, gdk::RGBA::BLACK);
            [ink(false), ink(true)]
        })
    };
    let role = |dark| {
        let palette = crate::paint::Palette {
            dark,
            ..host.palette()
        };
        palette.role(exact_scene::ColourRole::SelectedItemText)
    };
    let selected = [role(false), role(true)].map(|ink| Some(raster::rgba(ink.unwrap())));
    assert_eq!(inks("selected"), [[None; 2], selected]);
    let accent = Some(raster::rgba(0x8844ccff));
    assert_eq!(inks("accent"), [[accent; 2], [None; 2]]);
}

#[test]
fn each_instance_takes_its_shape_from_its_own_state() {
    let (mut host, catalogue) = open(
        r#"component App:
  state n = 1
  action grow:
    n = 2
  view:
    column:
      button "Grow" press=grow testId="grow"
      for k in [3, 4] key=k:
        svg width=24 height=24 viewBox="0 0 24 24" fill=(k == 3 ? "red" : "blue"):
          circle cx=12 cy=12 r=(k * n)
"#,
    );
    // The scene has no part in the change, so it publishes no revision.
    let radii = |host: &crate::Host| {
        let shapes = graphics(host, &catalogue);
        let radius = |g: &Graphic| match g.record.nodes[0].shape.as_ref().unwrap().geometry {
            record::Geometry::Ellipse { rx, .. } => rx as i32,
            _ => 0,
        };
        let mut radii: Vec<_> = shapes.values().map(radius).collect();
        radii.sort_unstable();
        radii
    };
    assert_eq!(radii(&host), [3, 4]);
    let revision = host.snapshot().header.revision;
    host.press(host.find("grow").unwrap()).unwrap();
    assert!(host.stale());
    host.frame().unwrap();
    assert_eq!(host.snapshot().header.revision, revision);
    assert_eq!(radii(&host), [6, 8]);
}

#[cfg(feature = "origin")]
#[test]
fn a_shape_alone_gives_the_window_of_a_collection_a_new_frame() {
    use crate::desktop::origin::tests::{device, target, wait_for};
    use crate::desktop::{worker, Action, LaunchUrl};
    let source = r#"type Note = { id: string, title: string }
collection notes: Note key id origin:
  order (id)
component Notebook:
  state n = 3
  action grow:
    n = n + 3
  view:
    column:
      button "Grow" press=grow
      svg width=24 height=24 viewBox="0 0 24 24" aria-label="Dot":
        circle cx=12 cy=12 r=n
      list virtualized=true height=100 estimated-item-height=48:
        for note in notes:
          row height=48:
            text note.title
"#;
    let radius = |frame: &worker::Frame| {
        let graphic = frame.controls.iter().find_map(|c| c.graphic.as_ref())?;
        match graphic.record.nodes[0].shape.as_ref()?.geometry {
            record::Geometry::Ellipse { rx, .. } => Some(rx),
            _ => None,
        }
    };
    let root = tempfile::tempdir().unwrap();
    device(root.path(), source, LaunchUrl::default(), |input, pages| {
        let frame = wait_for(input, pages, |f| radius(f) == Some(3.));
        input.send(Action::Presented(frame.receipt.id)).unwrap();
        let press = Action::Press(target(&frame, "Grow").unwrap());
        input.send(press).unwrap();
        wait_for(input, pages, |f| radius(f) == Some(6.));
    });
}

#[test]
fn seeded_submission_vector_paint_belongs_to_the_applied_scene() {
    let plan = contract::compile(
        r#"component App:
  state active = false
  action toggle:
    active = !active
  view:
    column:
      button "Change" press=toggle testId="change"
      if active:
        svg width=24 height=24 viewBox="0 0 24 24" fill="red":
          circle cx=12 cy=12 r=8
"#,
    )
    .unwrap();
    let mut host: crate::Host = crate::Host::boot(plan, "/", (), (), (300, 400)).unwrap();
    host.frame().unwrap();
    let change = host.find("change").unwrap();
    host.press(change).unwrap();
    let staged = host.stage();
    host.hold_presentation();
    host.press(change).unwrap();
    let vectors = &host.media.as_deref().unwrap().drawings;
    assert_eq!(vectors.len(), 2);
    assert!(vectors
        .iter()
        .all(|row| host.snapshot().item(row.node).is_some()));
    assert!(host.engine().image_and_vector_rows().unwrap().1.is_empty());
    host.present(staged).unwrap();
    assert!(host.media.as_deref().unwrap().drawings.is_empty());
}
