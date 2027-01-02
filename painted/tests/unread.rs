//! A drawing names what its other fields cannot hold.
mod support;
#[cfg(exact_vectors)]
use exact_painted::Figure;
use exact_painted::{read, read_part, Cast, Clip, Drawing, Part, Read, APART, POSED};

fn unread(element: &str) -> Vec<&'static str> {
    let page = support::source(&format!(
        "component Page:\n  view:\n    column width=200 height=200:\n      {element}\n"
    ));
    let read = read(page.snapshot()).unwrap();
    read.display.iter().filter_map(|d| d.unread).collect()
}

const SVG: &str = "svg width=20 height=20 viewBox=\"0 0 20 20\":\n        path d=\"M0 0H20V20Z\" fill=\"#ff0000\"";

#[cfg(not(exact_vectors))]
#[test]
fn a_scene_without_vector_rows_names_a_vector() {
    assert_eq!(unread(SVG), ["a vector"]);
}

#[cfg(exact_vectors)]
#[test]
fn a_vector_holds_its_parts() {
    let page = support::source(&format!(
        "component Page:\n  view:\n    column width=200 height=200:\n      {SVG}\n"
    ));
    let read = read(page.snapshot()).unwrap();
    assert!(read.display.iter().all(|drawing| drawing.unread.is_none()));
    let figures = read
        .display
        .iter()
        .filter_map(|drawing| drawing.figure.as_deref());
    let [Figure::Vector(vector)] = figures.collect::<Vec<_>>()[..] else {
        panic!("not one vector");
    };
    let sites: Vec<u32> = vector.parts.iter().map(|part| part.site).collect();
    assert_eq!(sites, [vector.site, vector.site + 1]);
    assert_eq!(vector.parts[1].fill, [1, 0xff0000ff, 0xff0000ff]);
    assert_eq!(read.owned.len(), 1);
}

#[test]
fn a_drawing_names_the_kinds_it_cannot_hold() {
    for (element, what) in [
        ("iframe src=\"/page/index.html\"", "a web view"),
        ("video src=\"/clip.mp4\" width=20 height=20", "a video"),
    ] {
        assert_eq!(unread(element).first(), Some(&what), "{element}");
    }
    let plain = "column width=20 height=20 background-color=\"#ff0000\" border-radius=4";
    assert_eq!(unread(plain), [""; 0]);
}

#[cfg(exact_native)]
#[test]
fn a_drawing_names_the_effect_it_cannot_hold() {
    let moved = "column width=20 height=20 translate=\"4px 0\"";
    assert_eq!(unread(moved), ["a transform"]);
    let still = "column width=20 height=20 transition=\"translate 1s\"";
    assert_eq!(unread(still), [""; 0]);
    let curved = "column width=20 height=20 border-radius=8 corner-shape=\"squircle\"";
    assert_eq!(unread(curved), [""; 0]);
}

#[cfg(exact_native)]
#[test]
fn a_box_is_in_its_place_until_its_exit_plays() {
    let shown = |motion: &str| {
        let page = support::source(&format!(
            "keyframes fade:\n  to opacity=0\n\ncomponent Page:\n  view:\n    column width=200 height=200:\n      column width=20 height=20 {motion}=\"fade 1s\"\n"
        ));
        let read = read(page.snapshot()).unwrap();
        let unread = read.display.iter().filter_map(|drawing| drawing.unread);
        (
            unread.collect::<Vec<_>>(),
            exact_painted::movers(page.snapshot()).count(),
        )
    };
    assert_eq!(shown("-exact-exit-animation"), (vec![], 0));
    assert_eq!(shown("animation"), (vec!["an animation"], 1));
}

#[cfg(exact_native)]
#[test]
fn a_box_with_a_transition_moves_only_once_it_is_elsewhere() {
    let movers = |shown: &str| {
        let page = support::source(&format!(
            "component Page:\n  view:\n    column width=200 height=200:\n      column width=20 height=20 {shown}\n"
        ));
        exact_painted::movers(page.snapshot()).count()
    };
    assert_eq!(movers("transition=\"translate 1s\""), 0);
    assert_eq!(movers("transition=\"translate 1s\" translate=\"4px 0\""), 1);
}

/// The lines of a Markdown text say how each run looks.
#[cfg(all(exact_native, exact_markdown_labels))]
#[test]
fn a_drawing_holds_markdown() {
    let shown = r#"text "**One** [two](https://example.org/)" markup="markdown""#;
    assert_eq!(unread(shown), [""; 0]);
}

#[cfg(exact_native)]
#[test]
fn a_drawing_knows_the_translucent_boxes_around_it() {
    let page = support::source(
        "component Page:\n  view:\n    column width=200 height=200:\n      column opacity=0.5:\n        text \"One\"\n        column opacity=0.25 overflow=\"hidden\":\n          text \"Two\"\n      text \"Three\" opacity=1\n",
    );
    let read = read(page.snapshot()).unwrap();
    let opacities = |text: &str| {
        let mut drawings = read.display.iter();
        let drawing = drawings.find(|d| d.text.as_deref() == Some(text)).unwrap();
        let around = std::iter::successors(drawing.faded.as_deref(), |it| it.around.as_deref());
        around.map(|it| it.opacity).collect::<Vec<_>>()
    };
    assert_eq!(opacities("One"), [0.5]);
    assert_eq!(opacities("Two"), [0.25, 0.5]);
    assert_eq!(opacities("Three"), [0.; 0]);
}

/// Only the hosts that can share one have the row that says what it is.
#[cfg(all(exact_native, exact_host_appkit))]
#[test]
fn a_template_is_drawn_for_its_picture_and_on_no_page() {
    let page = support::source(
        "component Page:\n  view:\n    column width=200 height=200:\n      text \"One\"\n      template id=\"report\" width=360 scale=2:\n        text \"Two\" testId=\"two\"\n",
    );
    let scene = page.snapshot();
    let words = |read: Read| -> Vec<_> {
        let drawn = read.display.into_iter().filter_map(|it| it.text);
        drawn.map(|text| text.to_string()).collect()
    };
    assert_eq!(words(read(scene).unwrap()), ["One"]);
    let part = Part {
        top: scene.parent(page.find("two")),
        ..Part::default()
    };
    assert_eq!(words(read_part(scene, part).unwrap()), ["Two"]);
}

/// The page of a host whose windows the uniform renderer draws.
#[cfg(any(exact_native, exact_box_paint))]
fn start_uniform(text: &str) -> support::Harness {
    use exact_core_plan::{native_tables::NativeTables, Links, StyleColumn};
    let links = exact_core_link::dynamic(StyleColumn::Web);
    let native = links.native.copied().unwrap_or(NativeTables::DYNAMIC);
    let native = native.with_uniform_renderer(true);
    let links = Links {
        native: Some(Box::leak(Box::new(native))),
        ..links
    };
    support::start_linked(contract::compile(text).unwrap(), links)
}

/// A build without the other rows of `exact_native` asks for these with `exact_box_paint`.
#[cfg(any(exact_native, exact_box_paint))]
#[test]
fn a_drawing_holds_the_gradient_and_the_shadows_of_its_box() {
    let page = start_uniform(
        "component Page:\n  view:\n    column width=100 height=50 background-image=\"linear-gradient(90deg, #ff0000, #0000ff)\" box-shadow=\"0 2px 4px #00000080, inset 1px 0 3px 5px #00ff00\"\n",
    );
    let read = read(page.snapshot()).unwrap();
    let decor = read.display.iter().find_map(|d| d.decor.as_deref());
    let decor = decor.unwrap();
    let [gradient] = &decor.gradients[..] else {
        panic!("{:?}", decor.gradients);
    };
    let line = gradient.line.map(|at| (at * 1000.).round() / 1000.);
    assert_eq!(line, [0., 0.5, 1., 0.5]);
    let stops = vec![(0., 0xff00_00ff), (1., 0x0000_ffff)];
    assert_eq!(gradient.stops, [stops.clone(), stops]);
    let shadows = decor.shadows.iter();
    let shadows: Vec<_> = shadows
        .map(|s| (s.inset, s.offset, s.blur, s.spread, s.colours))
        .collect();
    assert_eq!(
        shadows,
        [
            (false, [0., 2.], 4., 0., [0x0000_0080; 2]),
            (true, [1., 0.], 3., 5., [0x00ff_00ff; 2]),
        ]
    );
}

/// The shadow of a text is beside its box's own, and that of a box's content is with all that is in it.
#[cfg(exact_native)]
#[test]
fn a_drawing_holds_the_shadows_of_its_text_and_of_what_is_around_it() {
    use exact_scene::shadow::{encode_base64_wire, ShadowLayer};
    use exact_scene::{BoxShadow, Producer};
    let page = support::source(
        "component Page:\n  view:\n    column width=200 height=200:\n      column opacity=0.5:\n        row testId=\"row\":\n          text \"In\" testId=\"in\"\n      text \"Out\"\n",
    );
    let layer = |offset_x, offset_y, blur, colour| ShadowLayer {
        offset_x,
        offset_y,
        blur,
        light_rgba: colour,
        dark_rgba: colour,
        ..ShadowLayer::default()
    };
    let glyph = ShadowLayer {
        drop: true,
        glyph: true,
        ..layer(1., 0., 3., 0x0000_ffff)
    };
    let drop = ShadowLayer {
        drop: true,
        ..layer(0., 2., 4., 0xff00_00ff)
    };
    let around = layer(0., 1., 6., 0x00ff_00ff);
    let mut tables = page.snapshot().tables();
    for (name, layers) in [("in", vec![glyph]), ("row", vec![around, drop])] {
        let node = page.find(name);
        let row = BoxShadow {
            node,
            ..BoxShadow::default()
        };
        let wire = encode_base64_wire(&layers).unwrap();
        tables.sides.shadows.insert(node.into(), (row, wire));
    }
    let mut scene = exact_scene::Snapshot::default();
    let whole = Producer::new(1, 1).unwrap().walked(tables);
    scene.apply(&whole.unwrap().unwrap()).unwrap();
    let read = read(&scene).unwrap();
    assert!(read.display.iter().all(|it| it.unread.is_none()));
    let of = |text: &str| {
        let mut drawings = read.display.iter();
        drawings
            .position(|d| d.text.as_deref() == Some(text))
            .unwrap()
    };
    let (text, row) = (&read.display[of("In")], &read.display[of("In") - 1]);
    let cast = |offset, deviation, colour| Cast {
        offset,
        deviation,
        colours: [colour; 2],
    };
    let decor = text.decor.as_deref().unwrap();
    assert_eq!(decor.text, Some(cast([1., 0.], 3., 0x0000_ffff)));
    let box_shadows = &row.decor.as_deref().unwrap().shadows;
    assert_eq!(box_shadows.len(), 1);
    for drawing in [text, row] {
        let faded = drawing.faded.as_deref().unwrap();
        assert_eq!((faded.node, faded.opacity), (row.node, 1.));
        assert_eq!(faded.casts, [cast([0., 2.], 4., 0xff00_00ff)]);
        assert_eq!(faded.around.as_deref().unwrap().opacity, 0.5);
    }
    assert_eq!(read.display[of("Out")].faded, None);
}

/// A blur is with what a node shows by itself, and one of what is in it is named.
#[cfg(exact_native)]
#[test]
fn a_drawing_holds_the_blur_of_a_node_with_nothing_in_it() {
    use exact_scene::{ForegroundBlur, Producer};
    let page = support::source(
        "component Page:\n  view:\n    column width=200 height=200:\n      text \"One\" testId=\"one\"\n      row testId=\"row\":\n        text \"Two\"\n",
    );
    let nodes = ["one", "row"].map(|name| page.find(name));
    let mut tables = page.snapshot().tables();
    for node in nodes {
        let row = (ForegroundBlur::new(node, 4.), String::new());
        tables.sides.foreground_blurs.insert(node.into(), row);
    }
    let mut scene = exact_scene::Snapshot::default();
    let whole = Producer::new(1, 1).unwrap().walked(tables);
    scene.apply(&whole.unwrap().unwrap()).unwrap();
    let read = read(&scene).unwrap();
    let of = |node| read.display.iter().find(|it| it.node == node).unwrap();
    let blur = |node| of(node).decor.as_deref().unwrap().blur;
    assert_eq!(nodes.map(blur), [4.; 2]);
    let named = nodes.map(|node| of(node).unread);
    assert_eq!(named, [None, Some("a blur of what is in a box")]);
}

/// An alert that a button opens. `style` can give the page an order of its own to paint in.
#[cfg(exact_native)]
#[test]
fn what_a_command_opens_is_a_layer_and_not_on_the_page() {
    for style in ["", " position=\"relative\" z-index=1"] {
        let page = support::source(&format!(
            "component Page:\n  view:\n    column width=200 height=200:\n      row width=9 height=9{style}\n      dialog(id=\"ask\", role=\"alertdialog\", aria-label=\"Sure?\"):\n        text \"It is gone.\"\n        button(commandfor=\"ask\", command=\"close\"):\n          text \"OK\"\n      button(commandfor=\"ask\", command=\"show-modal\"):\n        text \"Ask\"\n"
        ));
        let ranks = page.snapshot().rows::<exact_scene::PaintOrder>();
        assert_eq!(ranks.is_empty(), style.is_empty());
        let read = read(page.snapshot()).unwrap();
        let faces: Vec<_> = read
            .display
            .iter()
            .filter_map(|d| d.text.as_deref())
            .collect();
        assert_eq!(faces, ["Ask"], "{style}");
        assert_eq!(read.layers.len(), 1);
        assert!(read.accessibility_text().contains("OK"));
    }
}

/// A part has what is in its top and none of what moves or clips the top.
#[test]
fn each_part_of_a_page_is_read_apart_from_the_others() {
    let page = support::source(
        "component Page:\n  view:\n    column width=200 height=200:\n      text \"Under\"\n      column opacity=0.5 overflow=\"hidden\":\n        column:\n          text \"In\"\n      text \"Over\" position=\"relative\"\n",
    );
    let s = page.snapshot();
    let whole = read(s).unwrap();
    let of = |drawing: &Drawing| drawing.text.as_deref() == Some("In");
    let top = s.parent(whole.display.iter().find(|it| of(it)).unwrap().node);
    let faces = |read: &Read| {
        let face = |d: &Drawing| d.unread.or(d.text.as_deref()).map(str::to_owned);
        read.display.iter().filter_map(face).collect::<Vec<_>>()
    };
    let apart = [top.unwrap()];
    let around = read_part(
        s,
        Part {
            apart: &apart,
            ..Part::default()
        },
    )
    .unwrap();
    assert_eq!(faces(&around), ["Under", APART, "Over"]);
    let part = read_part(
        s,
        Part {
            top,
            ..Part::default()
        },
    )
    .unwrap();
    assert_eq!(faces(&part), ["In"]);
    let text = part.display.iter().find(|it| of(it)).unwrap();
    assert!(text.faded.is_none() && text.within.is_none());
}

/// The texts of a page, with "Page" for the first page of its navigation.
fn beside_the_pages(source: &str, in_uikit: bool) -> String {
    let page = support::source(source);
    let s = page.snapshot();
    let mut entries = s.rows::<exact_scene::Entry>().values();
    let apart = [entries.next().unwrap().0.node];
    let part = Part {
        apart: &apart,
        ..Part::default()
    };
    let mut read = read_part(s, part).unwrap();
    if in_uikit {
        read.place_pages(s);
    }
    let face = |d: &Drawing| match d.unread {
        Some(APART) => Some("Page".to_owned()),
        _ => d.text.as_deref().map(str::to_owned),
    };
    let faces: Vec<_> = read.display.iter().filter_map(face).collect();
    faces.join(" ")
}

/// UIKit's view of a navigation covers the whole outlet, also where the pages have no box.
#[test]
fn a_page_can_be_where_uikit_has_it_in_its_outlet() {
    let faces = |root: &str, in_uikit: bool| {
        let source = format!(
            r#"routes nav:
  home "/" Home

component App:
  action goBack:
    nav = back(nav)
  view:
    {root}main navigationBack="back" position="relative":
        text "Behind" position="absolute" z-index=-1
        text "Before"
        column position="relative":
          text "Under" position="absolute"
          outlet
          text "Beside"
        text "After"

component Home:
  view:
    text "Page"
"#
        );
        beside_the_pages(&source, in_uikit)
    };
    // A root has no rank.
    let inner = "column:\n      ";
    assert_eq!(faces("", false), "Behind Before After Page Beside Under");
    assert_eq!(faces("", true), "Behind Before Page After Beside Under");
    assert_eq!(faces(inner, true), "Behind Before After Under Page Beside");
}

/// The view with UIKit's tabs is after the list of them, or over the box around the pages if that has a view.
#[cfg(exact_native)]
#[test]
fn the_pages_of_tabs_are_where_uikit_has_its_tabs() {
    let faces = |ground: &str, in_uikit: bool| {
        let source = format!(
            r##"routes nav:
  tab first "/"
  tab second "/second"

component App:
  action pick(tab: string):
    nav = select(nav, tab)
  view:
    main navigationKey=`${{top(nav).id}}` navigationBack="back" position="relative":
      text "Before"
      column {ground}:
        text "Under"
        for t in nav.tabs key=t.name:
          column role="tabpanel" id=`panel-${{t.name}}`:
            for e in t.stack key=e.id:
              column navigationKey=`${{e.id}}`:
                text "Page"
        text "Beside"
      text "Between"
      row role="tablist":
        button role="tab" aria-controls="panel-first" aria-selected=(nav.tab == "first") press=pick("first"):
          image "symbol:book"
          text "First"
        button role="tab" aria-controls="panel-second" aria-selected=(nav.tab == "second") press=pick("second"):
          image "symbol:book"
          text "Second"
      text "After"
"##
        );
        beside_the_pages(&source, in_uikit)
    };
    let ground = "background-color=\"#ffffff\" accent-color=\"#ff0000\"";
    assert_eq!(faces("", false), "Before Under Page Beside Between After");
    assert_eq!(faces("", true), "Before Under Beside Between Page After");
    assert_eq!(
        faces(ground, true),
        "Before Under Beside Page Between After"
    );
}

/// Such a button has no look of its own, so it fades while it is disabled, unless its author says how.
#[cfg(exact_native)]
#[test]
fn a_disabled_button_that_is_a_plain_box_is_faint() {
    let page = support::source(
        r##"component App:
  state presses = 0
  action go:
    presses = presses + 1
  view:
    column:
      button press=go dblclick=go disabled=true:
        text "Faint"
      button press=go dblclick=go disabled=true:
        :disabled:
          background-color="#ff0000"
        text "Own"
      button press=go dblclick=go:
        text "Full"
"##,
    );
    let read = read_part(page.snapshot(), Part::default()).unwrap();
    let face = |it: &Drawing| Some((it.text.clone()?, it.faded.as_ref().map(|by| by.opacity)));
    let faces: Vec<_> = read.display.iter().filter_map(face).collect();
    let wanted = [("Faint", Some(0.45)), ("Own", None), ("Full", None)];
    assert_eq!(faces, wanted.map(|(face, by)| (face.to_owned(), by)));
}

/// UIKit presents such a page over the whole window.
#[test]
fn a_presented_page_has_no_place_among_what_is_beside_it() {
    let mut page = support::source(
        r#"routes nav:
  home "/"
  note "/note" fullscreen

component App:
  action open:
    nav = push(nav, "/note")
  view:
    main navigationKey=`${top(nav).id}` position="relative":
      for e in stack(nav) key=e.id:
        column navigationKey=`${e.id}`:
          button "Open" press=open testId=`open-${e.name}`
      text "Beside"
"#,
    );
    support::press(&mut page, "open-home");
    let s = page.snapshot();
    let pages = s.rows::<exact_scene::Entry>().values();
    let apart: Vec<u32> = pages.map(|(row, _)| row.node).collect();
    let part = Part {
        apart: &apart,
        ..Part::default()
    };
    let mut read = read_part(s, part).unwrap();
    read.place_pages(s);
    let placed = read.display.iter().filter(|it| it.unread == Some(APART));
    assert_eq!(placed.map(|it| it.node).collect::<Vec<_>>(), apart[..1]);
}

/// The page around a turned box shows it, so it clips and fades it, and the box's own page does neither.
#[test]
fn a_turned_box_stands_in_its_place_with_its_opacity() {
    let page = support::source(
        "component Page:\n  view:\n    column width=200 height=200:\n      text \"Under\"\n      column overflow=\"hidden\" height=20:\n        column:\n          text \"In\"\n      text \"Over\"\n",
    );
    let s = page.snapshot();
    let whole = read(s).unwrap();
    let of = |drawing: &&Drawing| drawing.text.as_deref() == Some("In");
    let top = s.parent(whole.display.iter().find(of).unwrap().node);
    let top = top.unwrap();
    let (posed, faded) = ([top], [(top, 0.5)]);
    let around = Part {
        posed: &posed,
        faded: &faded,
        ..Part::default()
    };
    let shown = read_part(s, around).unwrap();
    let stands = shown
        .display
        .iter()
        .filter_map(|d| d.unread.or(d.text.as_deref()));
    assert_eq!(stands.collect::<Vec<_>>(), ["Under", POSED, "Over"]);
    let stands = shown.display.iter().find(|d| d.unread == Some(POSED));
    let stands = stands.unwrap();
    assert_eq!((stands.node, stands.within), (top, s.parent(top)));
    assert_eq!(stands.faded.as_ref().map(|faded| faded.opacity), Some(0.5));
    let own = Part {
        top: Some(top),
        ..around
    };
    let own = read_part(s, own).unwrap();
    let text = own.display.iter().find(of).unwrap();
    assert!(text.faded.is_none() && text.within.is_none());
    assert!(own.display.iter().all(|d| d.unread.is_none()));
}

/// A host that paints its own controls has a scene without opacities.
#[test]
fn a_host_can_say_how_faint_a_node_is() {
    let page = support::source(
        "component Page:\n  view:\n    column width=200 height=200:\n      column:\n        text \"In\"\n      text \"Out\"\n",
    );
    let s = page.snapshot();
    let whole = read(s).unwrap();
    let text = |read: &Read, face: &str| {
        let found = |it: &&Drawing| it.text.as_deref() == Some(face);
        read.display.iter().find(found).unwrap().clone()
    };
    let column = s.parent(text(&whole, "In").node).unwrap();
    let faded = &[(column, 0.5)];
    let part = Part {
        faded,
        ..Part::default()
    };
    let part = read_part(s, part).unwrap();
    let shown = text(&part, "In").faded.unwrap();
    assert_eq!((shown.node, shown.opacity), (column, 0.5));
    assert!(text(&part, "Out").faded.is_none());
}

#[cfg(exact_native)]
#[test]
fn the_view_of_a_part_moves_and_fades_it() {
    let page = support::source(
        "component Page:\n  view:\n    column width=200 height=200:\n      column opacity=0.5 transform=\"translateX(5px)\":\n        text \"In\"\n",
    );
    let s = page.snapshot();
    let whole = read(s).unwrap();
    let moved = |d: &&Drawing| d.unread == Some("a transform");
    let top = Some(whole.display.iter().find(moved).unwrap().node);
    let part = read_part(
        s,
        Part {
            top,
            ..Part::default()
        },
    )
    .unwrap();
    let apart = [top.unwrap()];
    let apart = Part {
        apart: &apart,
        ..Part::default()
    };
    let around = read_part(s, apart).unwrap();
    let stands = around.display.iter().find(|d| d.unread == Some(APART));
    assert!(stands.unwrap().faded.is_none());
    assert_eq!(part.display.len(), 2);
    assert!(part
        .display
        .iter()
        .all(|d| d.unread.is_none() && d.faded.is_none()));
}

/// The words of a run are in the glyph lines of its paragraph. The scene says apart where what is behind
/// them is.
#[cfg(exact_tier2_text)]
#[test]
fn a_run_with_a_background_has_a_box_in_the_drawing_of_its_paragraph() {
    use exact_scene::exgl::{encode_base64, encode_v3, ExglDocument};
    use exact_scene::{run_boxes, GlyphLines, Producer};
    let page = support::source(
        "component Page:\n  view:\n    column width=200 height=200:\n      text testId=\"whole\":\n        text \"Some \"\n        text \"marked\" background-color=\"#ffd60a\" testId=\"run\"\n        text \" words\"\n      text \"After\"\n",
    );
    let (whole, run) = (page.find("whole"), page.find("run"));
    let mut tables = page.snapshot().tables();
    let lines = encode_base64(&encode_v3(&ExglDocument {
        source_text: "Some marked words".into(),
        ..ExglDocument::default()
    }));
    let row = GlyphLines::new(whole, 0);
    tables.sides.glyph_lines.insert(whole.into(), (row, lines));
    let read = |tables| {
        let mut scene = exact_scene::Snapshot::default();
        let all = Producer::new(1, 1).unwrap().walked(tables);
        scene.apply(&all.unwrap().unwrap()).unwrap();
        read(&scene).unwrap()
    };
    let named = |read: &Read| {
        let named = read.display.iter().filter(|d| d.unread.is_some());
        named
            .map(|d| (d.node, d.unread.unwrap()))
            .collect::<Vec<_>>()
    };
    let without = read(tables.clone());
    assert_eq!(named(&without), [(run, exact_painted::RUN)]);

    // On two lines, the first with its start.
    let pieces = vec![
        [320, 0, 640, 1280, run_boxes::START],
        [0, 1280, 96, 1280, run_boxes::END],
    ];
    let (_, wire) = tables.sides.glyph_lines.get_mut(&whole.into()).unwrap();
    run_boxes::append(wire, &[(run, pieces)]);
    let read = read(tables);
    assert_eq!(named(&read), []);
    let decor = read.display.iter().find_map(|d| d.decor.as_ref()).unwrap();
    let [marked] = &decor.runs[..] else {
        panic!("{decor:?}")
    };
    assert_eq!(
        (marked.node, marked.paint.background_light),
        (run, 0xffd60aff)
    );
    let places = [
        ([5., 0., 10., 20.], [true, false]),
        ([0., 20., 1.5, 20.], [false, true]),
    ];
    assert_eq!(marked.pieces, places);
    assert!(read.owned.contains(&(run, whole)));
    let texts = read.display.iter().filter_map(|d| d.glyphs.as_deref());
    let texts: Vec<_> = texts.map(|lines| lines.source_text.as_str()).collect();
    assert_eq!(texts, ["Some marked words"]);
    assert!(read
        .display
        .iter()
        .any(|d| d.text.as_deref() == Some("After")));
}

/// Where no view has a material, the page has a colour for it, and never over one of the author's.
#[cfg(exact_native)]
#[test]
fn a_material_is_a_translucent_colour_or_that_of_its_view() {
    let page = support::source(
        "component Page:\n  view:\n    column width=200 height=200:\n      row testId=\"glass\" border-radius=4 box-shadow=\"0 2px 4px #000000\" backgroundMaterial=\"glass\":\n        text \"In\"\n      row testId=\"own\" background-color=\"#112233\" backgroundMaterial=\"thin\"\n",
    );
    let s = page.snapshot();
    let [glass, own] = ["glass", "own"].map(|name| page.find(name));
    let of = |read: &Read, node| {
        read.display
            .iter()
            .find(|it| it.node == node)
            .unwrap()
            .clone()
    };
    let shadows = |it: &Drawing| it.decor.as_ref().map_or(0, |decor| decor.shadows.len());

    let whole = read(s).unwrap();
    let part = Part {
        top: Some(glass),
        ..Part::default()
    };
    for read in [&whole, &read_part(s, part).unwrap()] {
        let drawn = of(read, glass);
        let paint = drawn.paint.unwrap();
        assert_eq!((drawn.unread, shadows(&drawn)), (None, 1));
        assert_eq!(
            [paint.background_light, paint.background_dark],
            [0xffff_ffb3, 0x2626_29b3]
        );
        assert_eq!([paint.top, paint.left], [0.5; 2]);
        assert_eq!(
            [paint.top_light, paint.top_dark],
            [0x0000_001f, 0xffff_ff2e]
        );
    }
    let paint = of(&whole, own).paint.unwrap();
    assert_eq!(
        [paint.background_light, paint.top.to_bits()],
        [0x1122_33ff, 0]
    );

    // A sheet or a box that moves keeps its shadow. The page has that of any other box, under its view.
    for (stay, left) in [(&[][..], 1), (&[glass], 0)] {
        let materials = Some(stay);
        let drawn = of(&read_part(s, Part { materials, ..part }).unwrap(), glass);
        assert_eq!((drawn.unread, shadows(&drawn)), (None, left));
        let paint = drawn.paint.unwrap();
        assert_eq!([paint.background_light, paint.top.to_bits()], [0; 2]);
    }
    let around = Part {
        apart: &[glass],
        materials: Some(&[glass]),
        ..Part::default()
    };
    let around = read_part(s, around).unwrap();
    let stands: Vec<_> = around
        .display
        .iter()
        .filter(|it| it.node == glass)
        .collect();
    let [shadow, view] = stands[..] else {
        panic!("{stands:?}")
    };
    assert_eq!((shadow.unread, shadows(shadow)), (None, 1));
    let paint = shadow.paint.unwrap();
    assert_eq!(
        [paint.background_light, paint.top_left_x.to_bits()],
        [0, 4f32.to_bits()]
    );
    assert_eq!(view.unread, Some(APART));
}

#[test]
fn what_is_not_displayed_has_no_place_on_the_page() {
    for style in ["", " position=\"relative\" z-index=1"] {
        let page = support::source(&format!(
            "component Page:\n  view:\n    column width=200 height=200:\n      row width=9 height=9{style}\n      row display=\"none\":\n        text \"Gone\"\n      button:\n        text \"Shown\"\n        text \"Gone too\" display=\"none\"\n"
        ));
        let read = read(page.snapshot()).unwrap();
        let faces: Vec<_> = read
            .display
            .iter()
            .filter_map(|d| d.text.as_deref())
            .collect();
        assert_eq!(faces, ["Shown"], "{style}");
        assert_eq!(read.hidden.len(), 2);
    }
}

/// AppKit shows the button in the menu bar.
#[cfg(all(exact_native, exact_host_appkit))]
#[test]
fn a_button_of_the_menu_bar_is_not_on_the_page() {
    let page = support::source(
        "component Page:\n  state n = 0\n  action add:\n    n = n + 1\n  view:\n    column width=200 height=200:\n      button -exact-menu=\"status\" aria-label=\"Tools\" press=add:\n        text \"Up there\"\n      button -exact-menu=\"file\" press=add:\n        text \"In both\"\n",
    );
    let read = read(page.snapshot()).unwrap();
    let faces: Vec<_> = read
        .display
        .iter()
        .filter_map(|d| d.text.as_deref())
        .collect();
    assert_eq!(faces, ["In both"]);
}

/// A commanded dialog inside a covered page or native bar is omitted as a layer on the page walk,
/// and drawn as its own part when presented over the covered page.
#[cfg(exact_native)]
#[test]
fn a_commanded_dialog_over_a_covered_page_is_still_drawn() {
    use exact_scene::{Covered, Dialog, Entry, Item, Kind, Node, Producer, Sides, Tables, Text};
    let item = |id, kind: Kind, children| Item {
        node: Node::new(id, 1, kind as u32, 0, 0., 0., 100., 20.),
        children,
    };
    let mut sides = Sides::default();
    sides.texts.insert(3, (Text::new(3), "Covered page".into()));
    sides.texts.insert(5, (Text::new(5), "Dialog text".into()));
    sides.texts.insert(7, (Text::new(7), "Top page".into()));
    sides.entries.insert(
        1,
        (
            Entry {
                visit: 1,
                node: 2,
                outlet: 1,
                order: 0,
                ..Entry::default()
            },
            String::new(),
        ),
    );
    sides.entries.insert(
        2,
        (
            Entry {
                visit: 2,
                node: 6,
                outlet: 1,
                order: 1,
                ..Entry::default()
            },
            String::new(),
        ),
    );
    // Cover node 2 both via an entry above it (entry 2 -> node 6) and via a whole native bar cover.
    sides
        .covered
        .insert(2, (Covered { node: 2, whole: 1 }, String::new()));
    sides.dialogs.insert(
        4,
        (
            Dialog {
                node: 4,
                kind: 1,
                commanded: 1,
                ..Dialog::default()
            },
            String::new(),
        ),
    );
    let tables = Tables {
        roots: vec![1],
        items: vec![
            item(1, Kind::Box, vec![2, 6]),
            item(2, Kind::Box, vec![3, 4]),
            item(3, Kind::Text, vec![]),
            item(4, Kind::Box, vec![5]),
            item(5, Kind::Text, vec![]),
            item(6, Kind::Box, vec![7]),
            item(7, Kind::Text, vec![]),
        ],
        sides,
    };
    let mut producer = Producer::new(1, 1).unwrap();
    let mut s = exact_scene::Snapshot::default();
    s.apply(&producer.walked(tables).unwrap().unwrap()).unwrap();

    // Whole-page read: node 2 and 3 are covered, node 4 is collected in `layers` (not `covered`),
    // and top page 6/7 is drawn.
    let page = read(&s).unwrap();
    assert_eq!(page.covered, [2, 3]);
    assert_eq!(page.layers, [4]);
    let page_texts: Vec<_> = page
        .display
        .iter()
        .filter_map(|d| d.text.as_deref())
        .collect();
    assert_eq!(page_texts, ["Top page"]);

    // Reading the commanded dialog as its own part draws it even though its enclosing page is covered.
    let dialog = read_part(
        &s,
        Part {
            top: Some(4),
            ..Part::default()
        },
    )
    .unwrap();
    assert!(dialog.covered.is_empty());
    let dialog_texts: Vec<_> = dialog
        .display
        .iter()
        .filter_map(|d| d.text.as_deref())
        .collect();
    assert_eq!(dialog_texts, ["Dialog text"]);
}

#[cfg(all(exact_tier2_text, not(exact_no_scene_colours)))]
#[test]
fn the_lines_of_a_text_have_the_looks_that_its_runs_say() {
    use exact_scene::exgl::{encode_base64, encode_v3, ExglDocument};
    use exact_scene::{GlyphLines, Producer};
    let page = support::source(
        "component Page:\n  view:\n    column width=200 height=200:\n      text testId=\"whole\" text-decoration=\"underline\" text-decoration-color=\"#ff0000\":\n        text \"Some \"\n        text \"marked\" text-decoration=\"line-through\" text-decoration-color=\"#00ff00\"\n        text \"Gone\" display=\"none\"\n        text \" words\"\n      text \"After\" testId=\"after\" text-decoration=\"underline\"\n",
    );
    let mut tables = page.snapshot().tables();
    for (name, words) in [("whole", "Some marked words"), ("after", "After")] {
        let lines = encode_base64(&encode_v3(&ExglDocument {
            source_text: words.into(),
            ..ExglDocument::default()
        }));
        let node = page.find(name);
        let row = GlyphLines::new(node, 0);
        tables.sides.glyph_lines.insert(node.into(), (row, lines));
    }
    let mut scene = exact_scene::Snapshot::default();
    let all = Producer::new(1, 1).unwrap().walked(tables);
    scene.apply(&all.unwrap().unwrap()).unwrap();
    let read = read(&scene).unwrap();
    let drawings = read.display.iter().filter(|d| d.glyphs.is_some());
    let lines: Vec<_> = drawings
        .map(|d| d.decor.as_deref().map_or(&[][..], |decor| &decor.lines))
        .collect();
    let seen: Vec<_> = lines[0]
        .iter()
        .map(|ink| (ink.end, ink.under, ink.through, ink.offset))
        .collect();
    let (red, lime) = (Some([0xff00_00ff; 2]), Some([0x00ff_00ff; 2]));
    let runs = [
        (5, red, None, None),
        (11, red, lime, None),
        (17, red, None, None),
        (u32::MAX, red, None, None),
    ];
    assert_eq!(seen, runs);
    let whole = page.find("whole");
    assert_eq!(lines[0].last().map(|ink| ink.node), Some(whole));
    assert_eq!((lines.len(), lines[1]), (2, &[][..]));
}

#[test]
fn a_scroller_shows_its_content_past_its_edges() {
    let page = support::source(
        r#"component App:
  view:
    column padding=20:
      scroll height=40 display="flex" flex-direction="row" overflow-x="scroll" overflow-y="hidden" scrollbar-width="none" -exact-scroll-clip-margin=8:
        box width=900 height=40 flex-shrink=0:
          text "In"
"#,
    );
    let s = page.snapshot();
    let read = read_part(s, Part::default()).unwrap();
    let text = read.display.iter().find(|it| it.text.is_some()).unwrap();
    let scroller = &read.clippers[0];
    assert_eq!(text.within, Some(scroller.node));
    let (x, y, width, height) = s.window_frame(scroller.node).unwrap();
    let wanted = (x, y - 8., width, height + 16.);
    assert_eq!(scroller.clip, wanted);
    assert_eq!(text.clip, Clip::Rectangle(wanted));
}

#[cfg(exact_inset_clip)]
#[test]
fn an_inset_clips_its_own_box_and_what_is_in_it() {
    use exact_painted::Clip;
    use exact_scene::{InsetClip, Producer, Side};
    let page = support::source(
        "component Page:\n  view:\n    column width=200 height=200 padding=10 overflow=\"hidden\":\n      column testId=\"cut\" width=100 height=40 padding=5:\n        column testId=\"inner\" width=50 height=20 background-color=\"#ff0000\"\n      column testId=\"after\" width=30 height=30 background-color=\"#ff0000\"\n",
    );
    let mut tables = page.snapshot().tables();
    let [cut, inner, after] = ["cut", "inner", "after"].map(|name| page.find(name));
    // The box is 110 by 50. Ten percent of it go at the top, 6 points below and 20 at the left.
    let row = InsetClip::new(cut, 10., 0., 6., 20., 1);
    InsetClip::of_mut(&mut tables.sides).insert(cut.into(), (row, String::new()));
    let mut scene = exact_scene::Snapshot::default();
    let all = Producer::new(1, 1).unwrap().walked(tables);
    scene.apply(&all.unwrap().unwrap()).unwrap();
    let read = read(&scene).unwrap();
    let of = |node| read.display.iter().find(|d| d.node == node).unwrap();
    let page = of(after).within;
    assert!(page.is_some());
    assert_eq!([cut, inner].map(|node| of(node).within), [Some(cut); 2]);
    let (x, y, ..) = of(cut).rectangle;
    let rest = (x + 20., y + 5., 90., 39.);
    let clips = [cut, inner].map(|node| of(node).clip.clone());
    assert_eq!(clips, [Clip::Rectangle(rest), Clip::Rectangle(rest)]);
    let clippers: Vec<_> = read.clippers.iter().map(|c| (c.node, c.within)).collect();
    assert_eq!(clippers, [(page.unwrap(), None), (cut, page)]);
    assert_eq!(read.clippers[1].clip, rest);
}
