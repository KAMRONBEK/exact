//! Lines and fields in a GTK window whose text layout measured with the window's own fonts.
use super::*;
use crate::desktop::fonts;
use gtk4::{cairo, gdk};

#[path = "hint_sizes.rs"]
mod hint_sizes;

/// A window that shows the first frame of these elements in an 800 by 400 column.
struct Shown {
    state: WindowState,
    controls: HashMap<String, (Target, crate::Rect)>,
    heard: mpsc::Receiver<Action>,
}

impl Shown {
    fn open(elements: &str) -> Self {
        let source = format!(
            "component App:\n  state note = \"jgÅ|\"\n  view:\n    column align-items=\"start\" background-color=\"#ffffff\":\n{elements}"
        );
        Self::plan(contract::compile(&source).unwrap())
    }

    fn plan(plan: exact_plan::Plan) -> Self {
        let (input, heard) = mpsc::channel();
        let mut state = super::semantics::button_window(input);
        state.window.set_default_size(800, 400);
        let context = state.window.pango_context();
        let [row, edges] = text::theme_row(false);
        let font = text::Font {
            row,
            edges,
            slider: 0.,
            round: context.is_round_glyph_positions(),
            theme: context.font_description(),
        };
        let start = work::<false, _, _>(plan, false, HashMap::new(), |_| {
            Ok((api::Images::default(), (), ()))
        });
        let actions = [Action::Size(800, 400), Action::End];
        let frames = worker_frames(Options::default(), actions, |channels| {
            start(font, channels)
        });
        let mut controls = HashMap::new();
        for frame in frames.unwrap() {
            for c in &frame.controls {
                if let Some(id) = &c.meta.test_id {
                    controls.insert(id.clone(), (c.target, c.rect));
                }
            }
            state.present(frame).unwrap();
        }
        state.window.present();
        composition::wait_for_editor_frame(&state.window);
        Self {
            state,
            controls,
            heard,
        }
    }

    fn widget(&self, id: &str) -> Widget {
        self.state.widgets[&self.controls[id].0].widget.clone()
    }

    /// The darkness of `width` by `height` pixels from the corner of an element.
    fn ink(&self, id: &str, width: usize, height: usize) -> Vec<u8> {
        let origin = gtk4::graphene::Point::new(0., 0.);
        let at = self.widget(id).compute_point(&self.state.fixed, &origin);
        self.ink_at(at.unwrap(), width, height)
    }

    fn ink_at(&self, at: gtk4::graphene::Point, width: usize, height: usize) -> Vec<u8> {
        let shot = gtk4::Snapshot::new();
        let paint = gtk4::WidgetPaintable::new(Some(&self.state.fixed));
        // A title bar takes some of the window, and another size would scale the picture.
        let (across, down) = (self.state.fixed.width(), self.state.fixed.height());
        gdk::prelude::PaintableExt::snapshot(&paint, &shot, across.into(), down.into());
        let mut image = cairo::ImageSurface::create(cairo::Format::ARgb32, 800, 400).unwrap();
        shot.to_node()
            .unwrap()
            .draw(&cairo::Context::new(&image).unwrap());
        let stride = image.stride() as usize;
        let data = image.data().unwrap();
        let (x, y) = (at.x() as usize, at.y() as usize);
        let rows = (y..y + height).map(|row| &data[row * stride + 4 * x..][..4 * width]);
        rows.flat_map(|row| {
            row.chunks(4)
                .map(|p| if p[3] == 0 { 0 } else { 255 - p[1] })
        })
        .collect()
    }
}

impl Drop for Shown {
    fn drop(&mut self) {
        self.state.window.destroy();
    }
}

const LINE: &str = "Wednesday 25 December";

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_only_an_authored_ellipsis_takes_the_end_of_a_long_line() {
    let line = |id: &str, styles: &str| {
        format!("      text \"{LINE}\" testId=\"{id}\" font-size=20 line-height=\"32px\" color=\"#000000\" white-space=\"nowrap\" {styles}\n")
    };
    let own = Shown::open(&line("whole", "")).controls["whole"].1.w;
    let near = f64::from(own) - 1. / 64.;
    let cut = "width=100 overflow=\"hidden\"";
    let half = "margin-left=0.5 overflow=\"hidden\" text-overflow=\"ellipsis\"";
    let short = 100. - 1. / 64.;
    let shown = Shown::open(
        &[
            line("whole", ""),
            line("past", "width=100"),
            line("centred", "width=100 text-align=\"center\""),
            line("cut", cut),
            line("clip", &format!("{cut} text-overflow=\"clip\"")),
            line("dots", &format!("{cut} text-overflow=\"ellipsis\"")),
            line("near", &format!("{half} width={near}")),
            line("free", &format!("{half} width={}", own + 40)),
            line(
                "half",
                &format!("margin-left=0.5 overflow=\"hidden\" width={short}"),
            ),
            line("dotted", &format!("{half} width={short}")),
        ]
        .concat(),
    );
    // Halfway through a pixel, the edges of the box are a pixel nearer than the line is long.
    assert_eq!(shown.controls["near"].1.w, own - 1);
    let wide = own as usize + 20;
    let height = shown.controls["whole"].1.h as usize;
    let ink = |id| shown.ink(id, wide, height);
    let whole = ink("whole");
    assert!(whole.iter().any(|&dark| dark > 200));
    for id in ["past", "centred"] {
        assert!(ink(id) == whole, "{id}");
    }
    let clipped: Vec<_> = (whole.iter().enumerate())
        .map(|(at, &dark)| if at % wide < 100 { dark } else { 0 })
        .collect();
    for id in ["cut", "clip"] {
        assert!(ink(id) == clipped, "{id}");
    }
    let dots = ink("dots");
    assert!(dots != clipped);
    assert!((0..dots.len()).all(|at| at % wide < 100 || dots[at] == 0));
    let line = |id| shown.ink(id, own as usize, height);
    assert!(line("near") == line("free"));
    // A line that is too long stays inside those edges.
    for id in ["half", "dotted"] {
        assert_eq!(shown.controls[id].1.w, 99, "{id}");
        let ink = ink(id);
        let inside = |at: usize| at % wide < 99;
        assert!((0..ink.len()).any(|at| inside(at) && ink[at] > 200), "{id}");
        assert!((0..ink.len()).all(|at| inside(at) || ink[at] == 0), "{id}");
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_a_large_field_holds_its_line_and_the_border_of_the_theme() {
    let field = |size: u32| {
        format!("      input aria-label=\"Note\" bind=note testId=\"field{size}\" font-size={size} font-family=\"serif\" font-weight=700 width=200\n")
    };
    let shown = Shown::open(&[field(12), field(32), field(48)].concat());
    for size in [12, 32, 48] {
        let id = format!("field{size}");
        let entry = shown.widget(&id).downcast::<Entry>().unwrap();
        let text = entry.delegate().and_downcast::<gtk4::Text>().unwrap();
        let line = entry.create_pango_layout(Some("jgÅ|")).pixel_size().1;
        // GTK gives a widget more than its request when it needs more.
        let bounds = entry.compute_bounds(&shown.state.fixed).unwrap();
        assert_eq!(bounds.height(), shown.controls[&id].1.h as f32, "{id}");
        assert!(text.height() >= line, "{id}: {} of {line}", text.height());
    }
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_a_text_that_wraps_shrinks_to_its_lines_and_no_further() {
    const FACT: &str = "The harbour bell rings twice at low tide";
    let text = |id: &str, styles: &str| {
        format!("      text \"{FACT}\" testId=\"{id}\" color=\"#000000\" width=200 {styles}\n")
    };
    let runs = "      text testId=\"runs\" color=\"#000000\" width=200 font-size=24 line-clamp=2 text-fit=\"shrink 50%\":\n        text \"The harbour bell \"\n        text \"rings twice at low tide\" font-size=36 font-weight=700\n";
    let shown = Shown::open(
        &[
            text("fits", "font-size=24 line-clamp=2 text-fit=\"shrink 50%\""),
            text("tall", "font-size=24 max-height=60 text-fit=\"shrink 50%\""),
            text("least", "font-size=24 line-clamp=2 text-fit=\"shrink 95%\""),
            text("own", "font-size=12 line-clamp=2 text-fit=\"shrink 50%\""),
            runs.into(),
        ]
        .concat(),
    );
    let drawn = |id: &str| {
        let label = shown.widget(id).downcast::<Label>().unwrap();
        let attributes = label.attributes().unwrap().attributes();
        let size = |a: &pango::Attribute| Some(a.downcast_ref::<pango::AttrSize>()?.size());
        let sizes = attributes.iter().filter_map(size).map(|size| size as f32);
        let sizes: Vec<_> = sizes.map(|size| size / pango::SCALE as f32).collect();
        (label.layout(), sizes)
    };
    for (id, height) in [("fits", i32::MAX), ("tall", 60)] {
        let (layout, sizes) = drawn(id);
        let [size] = sizes[..] else {
            panic!("{id}: {sizes:?}")
        };
        assert!((12. ..24.).contains(&size), "{id}: {size}");
        // A line can be exactly as wide as its box. The size is on a grid of 1/64 px.
        let lines = |size: f32| {
            let layout = layout.copy();
            let attributes = pango::AttrList::new();
            attributes.insert(pango::AttrSize::new_size_absolute(text::units(size)));
            layout.set_attributes(Some(&attributes));
            layout.set_ellipsize(pango::EllipsizeMode::None);
            layout.set_width(text::units(200.));
            layout.set_height(-1);
            layout.line_count() <= 2 && layout.pixel_size().1 <= height
        };
        assert!(lines(size) && !lines(size + 1. / 64.), "{id}: {size}");
        assert!(!layout.is_ellipsized() && layout.line_count() == 2, "{id}");
    }
    let (layout, sizes) = drawn("least");
    assert_eq!(sizes, [22.8125]);
    assert!(layout.is_ellipsized() && layout.line_count() == 2);
    let (layout, sizes) = drawn("own");
    assert_eq!((sizes, layout.is_ellipsized()), (vec![12.], false));
    // The run inside is half as large again as its paragraph, before and after.
    let (layout, sizes) = drawn("runs");
    let share = (sizes[1] - 1.5 * sizes[0]).abs();
    assert!(sizes[0] < 24. && share <= 1. / 64., "{sizes:?}");
    assert!(!layout.is_ellipsized() && layout.line_count() == 2);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_a_declared_font_draws_labels_fields_and_surfaces() {
    let folder = tempfile::tempdir().unwrap();
    let file = "assets/fonts/Square.ttf";
    std::fs::create_dir_all(folder.path().join("assets/fonts")).unwrap();
    // Every character of this font is as wide as the font is large.
    let font = include_bytes!("../../../../layout/corpus/data/flow-square.ttf");
    std::fs::write(folder.path().join(file), font).unwrap();
    let source = |name: &str, elements: &str| {
        format!("font \"{name}\" = \"{file}\"\ncomponent App:\n  view:\n    column align-items=\"start\":\n{elements}")
    };
    let line = |id: &str, family: &str| {
        format!("      text \"HOME\" testId=\"{id}\" font-size=20 font-family=\"{family}\"\n")
    };
    let elements = [
        line("label", "Board, serif"),
        line("mono", "monospace"),
        "      input value=\"HOME\" aria-label=\"Place\" testId=\"field\" font-size=20 font-family=\"Board, serif\"\n"
            .into(),
    ]
    .concat();
    let path = folder.path().join("app.contract");
    let compile = |name: &str| {
        std::fs::write(&path, source(name, &elements.replace("Board", name))).unwrap();
        contract::compile_path(&path).unwrap()
    };
    let plan = compile("Board");
    // GTK can have drawn text before the app's fonts are known.
    let early = Label::new(Some("HOME"));
    let list = text::stack(plan.stacks.len() as u16 - 1).unwrap();
    let attributes = pango::AttrList::new();
    attributes.insert(pango::AttrString::new_family(&list));
    attributes.insert(pango::AttrSize::new_size_absolute(20 * pango::SCALE));
    early.set_attributes(Some(&attributes));
    let drawn = || early.layout().pixel_size().0;
    assert_ne!(drawn(), 80);
    fonts::register(&plan, folder.path()).unwrap();
    assert_eq!(drawn(), 80);
    let shown = Shown::plan(plan);
    assert_eq!(
        (shown.controls["label"].1.w, fonts::width("Board")),
        (80, 80)
    );
    let field = shown.widget("field").downcast::<Entry>().unwrap();
    let drawn = field.delegate().unwrap().downcast::<gtk4::Text>().unwrap();
    let (last, _) = drawn.compute_cursor_extents(4);
    let (first, _) = drawn.compute_cursor_extents(0);
    assert_eq!(last.x() - first.x(), 80.);
    drop(shown);

    // A label whose list has other families is drawn again, though nothing else about it changes.
    #[cfg(feature = "signed-live")]
    {
        let label = "      text \"HOME\" testId=\"label\" width=100 height=40 font-size=20 color=\"#000000\" font-family=\"Board, serif\"\n";
        std::fs::write(&path, source("Board", label)).unwrap();
        let shown = Shown::plan(contract::compile_path(&path).unwrap());
        let before = shown.ink("label", 100, 40);
        let elsewhere = folder.path().join("elsewhere");
        fonts::register(&compile("Board"), &elsewhere).unwrap();
        assert!(shown.ink("label", 100, 40) == before);
        fonts::repaint(shown.state.window.upcast_ref());
        composition::wait_for_editor_frame(&shown.state.window);
        assert!(shown.ink("label", 100, 40) != before);
    }

    // The next family of the list draws the text of a missing file.
    let plan = compile("Gone");
    fonts::register(&plan, &folder.path().join("elsewhere")).unwrap();
    let shown = Shown::plan(plan);
    let serif = fonts::width("serif");
    assert!(serif != fonts::width("monospace") && serif != 80);
    assert!((shown.controls["label"].1.w - serif).abs() <= 1);
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn a_run_paints_the_box_that_it_reports_from_the_corner_of_the_page() {
    let source = r##"component App
  action point(inside: bool, e: HoverEvent)
    focus("line")
  view
    column align-items="start" background-color="#ffffff"
      view testId="box" hover=point width=40 height=20
      text id="line" testId="line" font-size=16 line-height="30px" color="#ffffff"
        text "One "
        text "two" hover=point background-color="#000000" padding="0 6px"
"##;
    let shown = Shown::plan(contract::compile(source).unwrap());
    let line = shown.controls["line"].1;
    let (w, h) = (line.w as usize, line.h as usize);
    let ink = shown.ink("line", w, h);
    // A menu bar stands over the page in the window's own box.
    let root = shown.state.window.child().unwrap();
    shown.state.window.set_child(None::<&Widget>);
    let bars = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    let bar = Fixed::new();
    bar.set_size_request(1, 37);
    bars.append(&bar);
    bars.append(&root);
    shown.state.window.set_child(Some(&bars));
    composition::wait_for_editor_frame(&shown.state.window);
    let hover = |id: &str, signal: &str, x: f64, y: f64| {
        let controllers = shown.widget(id).observe_controllers();
        let motion = (0..controllers.n_items())
            .filter_map(|i| controllers.item(i))
            .find_map(|c| c.downcast::<gtk4::EventControllerMotion>().ok());
        motion.unwrap().emit_by_name::<()>(signal, &[&x, &y]);
        shown.heard.try_iter().find_map(|action| match action {
            Action::Hover(_, at, _) => at,
            _ => None,
        })
    };
    let at = shown.controls["box"].1;
    let heard = hover("box", "enter", 1., 1.);
    assert_eq!(heard, Some([at.x, at.y, at.w, at.h].map(|n| n as f32)));
    let heard = hover(
        "line",
        "motion",
        f64::from(line.w) - 2.,
        f64::from(line.h) / 2.,
    );
    let [x, y, width, height] = heard.unwrap().map(|n| n as usize);
    let (x, y) = (x - line.x as usize, y - line.y as usize);
    assert!(height < h, "a box leaves the line height clear");
    let dark = |x: usize, y: usize| ink[y * w + x] == 255;
    for row in 0..h {
        let inside = (y..y + height).contains(&row);
        for x in [x, x + width - 1] {
            assert_eq!(dark(x, row), inside, "{x} {row}");
        }
    }
    assert!(!dark(x - 1, h / 2));
    assert_eq!(hover("line", "motion", 2., f64::from(line.h) / 2.), None);
    // A screen reader finds the text once, under the label.
    let label = gtk4::AccessibleProperty::Label;
    let paragraph = shown.widget("line");
    assert!(!gtk4::test_accessible_has_property(&paragraph, label));
    let text = paragraph.first_child().and_downcast::<Label>().unwrap();
    assert!(gtk4::test_accessible_has_property(&text, label));
}

/// The words that a button shows in a label of its own.
fn caption(widget: &Widget) -> Option<Label> {
    let children = std::iter::successors(widget.first_child(), |w| w.next_sibling());
    let here = widget.clone().downcast().ok();
    here.or_else(|| children.into_iter().find_map(|w| caption(&w)))
}

#[gtk4::test]
#[ignore = "requires a GTK display"]
fn seeded_a_button_shows_all_its_words_where_it_has_room() {
    let words = [
        "Copy",
        "New window",
        "Check for an update",
        "Wi-Fi",
        "AV To",
    ];
    let looks = [
        "",
        "font-size=13 font-weight=700",
        "font-size=20",
        "font-family=\"monospace\"",
        "padding=0",
    ];
    // A fraction of a pixel in the place of a button must not cost it a letter.
    let all = || {
        words
            .iter()
            .flat_map(|word| looks.map(|look| (*word, look)))
    };
    let buttons = all().enumerate().map(|(i, (word, look))| {
        let left = i as f32 * 0.3;
        format!("      button \"{word}\" {look} margin-left={left} testId=\"b{i}\"\n")
    });
    let symbol = "      button testId=\"symbol\":\n        image \"symbol:star\" alt=\"\"\n        text \"New window\"\n";
    let shown = Shown::open(&(buttons.collect::<String>() + symbol));
    let check = |id: &str, word: &str| {
        let label = caption(&shown.widget(id)).unwrap();
        assert_eq!(label.text(), word, "{id}");
        assert!(!label.layout().is_ellipsized(), "{id}: {word}");
        shown.controls[id].1.w
    };
    let widths: Vec<_> = all()
        .enumerate()
        .map(|(i, (word, _))| check(&format!("b{i}"), word))
        .collect();
    check("symbol", "New window");
    // A longer title makes a wider button.
    assert!(widths[0] < widths[looks.len()] && widths[looks.len()] < widths[2 * looks.len()]);
}
