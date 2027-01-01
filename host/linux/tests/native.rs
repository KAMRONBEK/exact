//! A platform can take the faces without changing layout or input (LLP 1231).
use exact_core_link::dynamic_images;
use exact_core_plan::{Admitted, Links, StyleColumn};
use exact_linux::host::{ExactApp, Host};
use exact_scene::text::{Measurement, StyledPlatform};
use exact_scene::Kind;
use std::cell::Cell;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::Arc;

const FORM: &str = r##"component App
  state saved = false
  action save
    saved = true
  view
    column padding=10 gap=10 background-color="#336699"
      input testId="name" aria-label="Name" height=40
      button "Save" testId="save" press=save height=40
      text (saved ? "Saved" : "Ready") testId="status"
"##;

#[test]
fn seeded_panel_metrics_overlap_native_rows() {
    struct Desktop;
    impl StyledPlatform for Desktop {
        fn measure(&self, _: &Measurement<'_>) -> exact_scene::Metrics {
            exact_scene::Metrics::new(70.0, 38.0, 22.0)
        }
    }
    let source = r#"component App:
  action tap:
    close()
  view:
    column:
      button press=tap appearance="none" testId="first":
        text "One"
      button press=tap appearance="none" testId="second":
        text "Two"
"#;
    let spacing = |platform: Box<dyn StyledPlatform>| {
        let plan = contract::compile(source).unwrap();
        let links = dynamic_images(StyleColumn::Neutral);
        let host: Host =
            Host::boot_measured(plan, "/", (), (), (320, 200), links, platform).unwrap();
        let painted = host.stage();
        let top = |name| {
            let id = host.find(name).unwrap();
            painted
                .controls
                .iter()
                .find(|c| c.node == id)
                .unwrap()
                .rect
                .y
        };
        top("second") - top("first")
    };
    assert!(spacing(Box::new(exact_linux::font::Measurer)) < 38);
    assert_eq!(spacing(Box::new(Desktop)), 38);
}

fn open(app: &Arc<ExactApp>, admitted: &Admitted<true, { u32::MAX }>, id: u64) -> Host {
    Host::boot_window_measured(
        (app, admitted),
        (id, "/"),
        ((), ()),
        (250, 200),
        || {},
        Box::new(exact_linux::font::Measurer),
    )
    .unwrap()
}

/// Each window opens from the one inspection of its app's plan.
#[test]
fn seeded_a_window_does_not_inspect_the_plan_again() {
    thread_local!(static READ: Cell<usize> = const { Cell::new(0) });
    let links = Links {
        opcodes: |name| {
            READ.set(READ.get() + 1);
            (dynamic_images(StyleColumn::Neutral).opcodes)(name)
        },
        ..dynamic_images(StyleColumn::Neutral)
    };
    let app = ExactApp::new(contract::compile(FORM).unwrap());
    let admitted = <Host>::admit(app.plan().clone(), links).unwrap();
    assert!(READ.take() > 0);
    for id in [1, 2] {
        let host = open(&app, &admitted, id);
        assert_eq!(host.text("status").as_deref(), Some("Ready"));
    }
    assert_eq!(READ.get(), 0);
}

/// Another app's plan, or links without the engine's route check, open no window.
#[test]
fn seeded_a_window_refuses_an_inspection_made_for_another_host() {
    let links = || dynamic_images(StyleColumn::Neutral);
    let app = ExactApp::new(contract::compile(FORM).unwrap());
    let own = <Host>::admit(app.plan().clone(), links()).unwrap();
    let other = <Host>::admit(contract::compile(FORM).unwrap(), links()).unwrap();
    let bare = Admitted::new(app.plan().clone(), links()).unwrap();
    for (admitted, opens) in [(own, true), (other, false), (bare, false)] {
        let opened = catch_unwind(AssertUnwindSafe(|| open(&app, &admitted, 1)));
        assert_eq!(opened.is_ok(), opens);
    }
}

#[test]
fn native_faces_leave_the_ground_and_the_presented_targets() {
    let mut host = Host::boot(contract::compile(FORM).unwrap(), "/", (), (), (250, 200)).unwrap();
    let button = host.find("save").unwrap();
    let field = host.find("name").unwrap();
    let normal = host.stage();
    let mut leaves = Vec::new();
    let native = host.stage_with(|id, kind, rect| {
        if kind == Kind::Box {
            return false;
        }
        leaves.push((id, kind, rect));
        true
    });
    assert_eq!(normal.visited, native.visited);
    assert_eq!(normal.controls, native.controls);
    assert_eq!(leaves.len(), 3, "the button's text belongs to its face");
    let save = normal.controls.iter().find(|c| c.node == button).unwrap();
    assert!(leaves.contains(&(button, Kind::Button, save.rect)));
    let (x, y) = (save.rect.x + 6, save.rect.y + 6);
    let at = (y * 250 + x) as usize;
    assert_eq!(native.frame.pixels[at], 0xff336699);
    assert_ne!(normal.frame.pixels[at], native.frame.pixels[at]);
    host.present(native).unwrap();
    host.pointer_down(x as f32, y as f32).unwrap();
    host.pointer_up(x as f32, y as f32).unwrap();
    host.frame().unwrap();
    assert_eq!(host.text("status").as_deref(), Some("Saved"));
    host.enter(field, "Café".into()).unwrap();
    assert_eq!(host.field_text(field), "Café");
}

#[test]
fn seeded_double_drawing_leaves_ink_in_a_native_button() {
    let host = Host::boot(contract::compile(FORM).unwrap(), "/", (), (), (250, 200)).unwrap();
    let seeded = host.stage_with(|_, kind, _| kind != Kind::Button);
    let save = host.find("save").unwrap();
    let rect = seeded
        .controls
        .iter()
        .find(|c| c.node == save)
        .unwrap()
        .rect;
    let blank = |x: i32| seeded.frame.pixels[((rect.y + 6) * 250 + x) as usize] == 0xff336699;
    assert!(blank(rect.x - 1));
    assert!(!blank(rect.x + 6));
}

// A host with `native-fields` draws its own faces.
#[cfg(not(feature = "native-fields"))]
#[test]
fn seeded_inactive_field_labels_keep_spaces_mask_passwords_and_leave_editing_to_the_host() {
    use exact_linux::frame::Frame;
    use exact_linux::paint::{paint_native, Label, Native, Quad, Surface, View};
    use exact_scene::text::WhiteSpace;
    use std::collections::HashMap;

    #[derive(Default)]
    struct Labels(Vec<String>);
    impl Native for Labels {
        fn label(
            &mut self,
            view: &View<'_>,
            frame: &mut Frame,
            label: Label<'_>,
            _: &mut Option<&mut Vec<Quad>>,
        ) -> bool {
            assert!(label.field(view) && !label.button);
            assert_eq!(frame.pixel(0, label.rect.y), Some(0xff00_0000));
            assert_eq!(frame.pixel(8, label.rect.y), Some(0xffff_ffff));
            assert_eq!(
                label.ink,
                if label.text == "Title" || label.text.is_empty() {
                    0x9999_99ff
                } else {
                    0x0000_00ff
                }
            );
            assert_eq!(label.white_space, WhiteSpace::Pre);
            assert_eq!(label.rect, label.clip.rect);
            assert_eq!((label.rect.x, label.rect.w), (4, 112));
            self.0.push(label.text.to_owned());
            true
        }
    }

    let source = r#"component App:
  view:
    column background-color="red":
      input testId="title" placeholder="Title" aria-label="Title" width=120 height=32
      input testId="code" type="password" aria-label="Code" width=120 height=32
"#;
    let size = (160, 80);
    let host = Host::boot(contract::compile(source).unwrap(), "/", (), (), size).unwrap();
    let title = host.find("title").unwrap();
    let code = host.find("code").unwrap();
    let mut labels = Labels::default();
    let ordinary = host.stage_native(Vec::new(), &mut labels, |_| Default::default());
    assert!(labels.0.is_empty());
    paint_native(&host.view(), Surface::default(), &mut labels);
    assert_eq!(labels.0, ["Title", ""]);
    labels.0.clear();
    let mut view = View {
        typed: &HashMap::from([(code, "abc".into())]),
        ..host.view()
    };
    let painted = paint_native(&view, Surface::default(), &mut labels);
    assert_eq!(painted.controls, ordinary.controls);
    assert_eq!(labels.0, ["Title", "***"]);
    labels.0.clear();
    let edits = HashMap::from([(title, "One  two".into()), (code, "abc".into())]);
    view.typed = &edits;
    view.focus = Some(code);
    paint_native(&view, Surface::default(), &mut labels);
    assert_eq!(labels.0, ["One  two"]);
    labels.0.clear();
    view.caret = Some(title);
    let editing = paint_native(&view, Surface::default(), &mut labels);
    assert!(labels.0.is_empty());
    assert_eq!(editing.frame, exact_linux::paint::paint(&view).frame);
}

// A host with `native-fields` draws its own faces.
#[cfg(not(feature = "native-fields"))]
#[test]
fn seeded_native_fields_keep_the_authored_frame_and_palette() {
    use exact_linux::paint::{paint_native, Label, Native, Quad, Surface, View};
    use exact_linux::Frame;

    #[derive(Default)]
    struct Labels(Vec<(String, u32)>);
    impl Native for Labels {
        fn label(
            &mut self,
            _: &View<'_>,
            _: &mut Frame,
            label: Label<'_>,
            _: &mut Option<&mut Vec<Quad>>,
        ) -> bool {
            self.0.push((label.text.to_owned(), label.ink));
            true
        }
    }

    let source = r##"component App:
  view:
    column width=120 height=128:
      textarea testId="title" appearance="none" placeholder="Title" aria-label="Title" width=120 height=32 background-color="transparent" border-width=0:
        ::placeholder:
          color="light-dark(#345678,#abcdef)"
      input testId="code" type="password" aria-label="Code" width=120 height=32 color="CanvasText" background-color="light-dark(#fedcba,#112233)" border-width=1 border-style="solid" border-color="#334455"
      input testId="plain" aria-label="Plain" width=120 height=32
      input testId="local" aria-label="Local" width=120 height=32 color-scheme="dark"
"##;
    let host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (120, 128)).unwrap();
    let values = std::collections::HashMap::from(
        ["code", "plain", "local"].map(|id| (host.find(id).unwrap(), "abc".to_string())),
    );
    let view = View {
        typed: &values,
        ..host.view()
    };
    let panel = host.stage();
    assert_eq!(panel.frame.pixel(0, 8), Some(0xff00_0000));
    assert_eq!(exact_linux::paint::paint(&host.view()).frame, panel.frame);
    let hardware = host.stage_layers::<true>(Vec::new(), &mut Vec::new(), |_| Default::default());
    assert_eq!(hardware.frame, panel.frame);
    let editor = View {
        focus: host.find("title"),
        caret: host.find("title"),
        ..host.view()
    };
    let editing = paint_native(&editor, Surface::default(), &mut Labels::default());
    assert_eq!(editing.frame.pixel(4, 8), Some(0xffff_ffff));
    assert_eq!(editing.frame.pixel(5, 8), Some(0xff00_0000));
    for (dark, canvas, fill, hint, ink) in [
        (
            false,
            0xffff_ffff,
            0xfffe_dcba,
            0x3456_78ffu32,
            0x0000_00ffu32,
        ),
        (true, 0xff12_1212, 0xff11_2233, 0xabcd_efff, 0xffff_ffff),
    ] {
        let mut labels = Labels::default();
        let surface = Surface {
            dark,
            backdrop: None,
        };
        let painted = paint_native(&view, surface, &mut labels);
        let fallback = paint_native(&view, surface, &mut |_, _, _| false);
        assert_eq!(fallback.controls, panel.controls);
        for y in [8, 40, 72, 104] {
            for x in [0, 110] {
                assert_eq!(fallback.frame.pixel(x, y), painted.frame.pixel(x, y));
            }
        }
        assert!(fallback.frame.pixels[..120 * 32].contains(&hint.rotate_right(8)));
        let mut masked = values.clone();
        masked.insert(host.find("code").unwrap(), "***".to_string());
        let masked = View {
            typed: &masked,
            ..host.view()
        };
        let secret = paint_native(&masked, surface, &mut |_, _, _| false);
        assert_eq!(fallback.frame, secret.frame);
        assert_eq!(painted.frame.pixel(0, 8), Some(canvas));
        assert_eq!(painted.frame.pixel(8, 8), Some(canvas));
        assert_eq!(painted.frame.pixel(0, 40), Some(0xff33_4455));
        assert_eq!(painted.frame.pixel(8, 40), Some(fill));
        assert_eq!(painted.frame.pixel(0, 72), Some(ink.rotate_right(8)));
        assert_eq!(painted.frame.pixel(8, 72), Some(canvas));
        assert_eq!(painted.frame.pixel(0, 104), Some(0xffff_ffff));
        assert_eq!(painted.frame.pixel(8, 104), Some(0xff12_1212));
        assert_eq!(
            labels.0,
            [
                ("Title".into(), hint),
                ("***".into(), ink),
                ("abc".into(), ink),
                ("abc".into(), 0xffff_ffff)
            ]
        );
    }
}

#[test]
fn seeded_markdown_paints_the_line_breaks_it_measured() {
    let paint = |space: &str| {
        let source = format!(
            r#"component App:
  view:
    text "First\n\nLast" markup="markdown" white-space="{space}" width=180 height=96
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut host = Host::boot(plan, "/", (), (), (180, 96)).unwrap();
        host.frame().unwrap().pixels.clone()
    };
    let lines = paint("pre-wrap");
    assert!(lines != paint("nowrap"));
    assert!(lines == paint("normal"));
}

/// Where another renderer draws the page, the frame has the controls and their own boxes alone.
#[cfg(feature = "drawn-elsewhere")]
#[test]
fn a_page_that_is_drawn_elsewhere_leaves_the_box_of_a_control() {
    use exact_linux::{
        frame::Frame,
        paint::{paint_native, Native, Surface},
    };
    struct Elsewhere;
    impl Native for Elsewhere {
        fn composes(&self) -> bool {
            true
        }
        fn lift(&mut self, frame: &mut Frame, _: &[(u32, (f32, f32))]) {
            frame.pixels.fill(0);
        }
    }
    let source = r##"component App:
  state note = ""
  action edit(next: string):
    note = next
  view:
    column width=160 height=80 background-color="#0000ff":
      column width=20 height=20 background-color="#00ff00"
      input value=note input=edit aria-label="Note" width=100 height=40 background-color="#ff0000" border="4px solid #000000"
      canvas surface=meter() width=100 height=20 background-color="#00ff00" border="4px solid #000000" position="absolute" left=60 top=0
"##;
    let host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (160, 80)).unwrap();
    let frame = paint_native(&host.view(), Surface::default(), &mut Elsewhere).frame;
    let pixel = |x, y| frame.pixel(x, y).unwrap();
    assert_eq!((pixel(10, 10), pixel(150, 70)), (0, 0));
    assert_eq!((pixel(2, 40), pixel(50, 40)), (0xff00_0000, 0xffff_0000));
    // So is that of a view of its own.
    assert_eq!((pixel(62, 10), pixel(80, 10)), (0xff00_0000, 0xff00_ff00));
}

/// The sign of a refresh is over the rows, which another renderer draws, and under what covers the
/// scroller.
#[cfg(all(feature = "drawn-elsewhere", feature = "pull-refresh"))]
#[test]
fn a_page_that_is_drawn_elsewhere_hears_where_the_sign_of_a_refresh_is() {
    use exact_linux::{
        frame::Frame,
        paint::{paint_native, Native, Surface},
        Rect,
    };
    /// What it was told, in order, and whether the frame has the sheet of the last one.
    #[derive(Default)]
    struct Elsewhere(Vec<(Kind, Rect)>, bool);
    impl Native for Elsewhere {
        fn composes(&self) -> bool {
            true
        }
        fn shows(&mut self, _: u32, kind: Kind, seen: Rect, _: bool) -> bool {
            self.0.push((kind, seen));
            self.1 = false;
            true
        }
        fn turn(&mut self, _: &mut Frame) {
            self.1 = true;
        }
    }
    let source = r##"component App:
  state busy = true
  action reload:
    busy = true
  view:
    column width=160 height=100:
      scroll width=160 height=100 refresh=reload refreshing=busy:
        text "Row" height=40 flex-shrink=0
      column position="absolute" left=0 top=0 width=160 height=20 background-color="#ff0000"
"##;
    let host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (160, 100)).unwrap();
    let mut told = Elsewhere::default();
    paint_native(&host.view(), Surface::default(), &mut told);
    let sign = (Kind::Progress, Rect::snap(62., 12., 36., 36.));
    let order = told.0.iter().map(|it| it.0).collect::<Vec<_>>();
    assert_eq!(order, [Kind::Text, Kind::Progress, Kind::Box]);
    assert_eq!(told.0[1], sign);
    assert!(told.1);
}

#[cfg(feature = "glass")]
mod glass {
    use super::Host;
    use exact_linux::paint::{paint_native, Glass, Native, Surface};

    struct Presenter(Glass);

    impl Native for Presenter {
        fn glass(&self) -> Option<Glass> {
            Some(self.0)
        }
    }

    #[test]
    fn seeded_filters_the_backdrop_inside_the_rounded_box_before_painting_children() {
        let source = r##"component App
  view
    column width=160 height=80 background-color="#000000"
      column position="absolute" left=80 width=80 height=80 background-color="#ffffff" testId="clear"
      column position="absolute" left=16 top=8 width=1 height=1 background-color="#00ff00" testId="corner"
      column position="absolute" left=16 top=8 width=128 height=64 border-radius=16 backgroundMaterial="glass" background-color="transparent"
        column width=4 height=4 position="absolute" left=64 top=16 background-color="#ff0000"
"##;
        let host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (160, 80)).unwrap();
        let view = host.view();
        let render = |backdrop: Option<&str>, glass| {
            let surface = Surface {
                dark: backdrop.is_some(),
                backdrop: backdrop.map(|name| host.find(name).unwrap()),
            };
            paint_native(&view, surface, &mut Presenter(glass)).frame
        };
        let plain = exact_linux::paint::paint(&view).frame;
        let ordinary = paint_native(&view, Surface::default(), &mut |_, _, _| false);
        assert_eq!(ordinary.frame, plain);
        let glass = render(None, Glass::Filter);
        assert_eq!(plain.pixel(79, 40), Some(0xff00_0000));
        assert_eq!(plain.pixel(80, 40), Some(0xffff_ffff));
        assert_eq!(glass.pixel(80, 24), Some(0xffff_0000));
        assert_eq!(glass.pixel(16, 8), Some(0xff00_ff00));
        assert_eq!(glass.pixel(79, 7), plain.pixel(79, 7));
        let channel = |x| glass.pixel(x, 40).unwrap() & 255;
        assert!(channel(79) > 64 && channel(80) < 192);
        assert_eq!((channel(20), channel(138)), (0, 255));

        let corner = render(Some("corner"), Glass::Filter);
        assert_eq!(corner.pixel(16, 8), Some(0));
        assert_eq!(corner.pixel(79, 40), glass.pixel(79, 40));

        let disabled = render(None, Glass::Canvas);
        assert_eq!(disabled.pixel(79, 40), Some(0xffff_ffff));
        assert_eq!(disabled.pixel(80, 24), Some(0xffff_0000));
        let fallback = render(Some("clear"), Glass::Filter);
        assert_eq!(fallback.pixel(79, 40), Some(0xff12_1212));
        assert_eq!(fallback.pixel(80, 40), Some(0xff12_1212));
        assert_eq!(fallback.pixel(80, 7), Some(0));
    }

    #[test]
    fn seeded_samples_current_native_ink_without_a_box_fill() {
        use exact_linux::frame::{Grid, SQUARE};
        use exact_linux::paint::{Label, Quad, View};
        use exact_linux::Frame;

        struct Ink(u32);
        impl Native for Ink {
            fn glass(&self) -> Option<Glass> {
                Some(Glass::Filter)
            }

            fn grid(&self) -> Grid {
                Grid::new((24, 20), (36, 30))
            }

            fn label(
                &mut self,
                _: &View<'_>,
                frame: &mut Frame,
                label: Label<'_>,
                _: &mut Option<&mut Vec<Quad>>,
            ) -> bool {
                let grid = self.grid();
                frame.fill(grid.rect(label.rect), SQUARE, grid.clip(label.clip), self.0);
                true
            }
        }
        let source = r##"component App
  view
    column width=24 height=20 background-color="#ffffff"
      text "I" width=12 height=20
      column position="absolute" width=24 height=20 backgroundMaterial="glass"
"##;
        let host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (24, 20)).unwrap();
        let surface = Surface::default();
        let view = host.view();
        for (ink, expected) in [(0x000000ff, 0xff808080), (0xff0000ff, 0xffff8080)] {
            let frame = paint_native(&view, surface, &mut Ink(ink)).frame;
            assert_eq!(frame.pixel(0, 0), Some(expected));
            assert_eq!(frame.pixel(35, 29), Some(expected));
        }
    }

    #[test]
    fn seeded_layers_tint_fill_and_border_over_the_filter_or_canvas() {
        let source = r##"component App
  view
    column width=24 height=20 background-color="#000000"
      column width=12 height=20 background-color="#ffffff"
      column position="absolute" width=24 height=20 backgroundMaterial="glass" -exact-glass-tint="light-dark(#ff000080,#0000ff80)" background-color="#00ff0080" border="1px solid green"
"##;
        let host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (24, 20)).unwrap();
        // Half green over half red or blue, on grey ink or the local canvas.
        for (glass, dark, expected) in [
            (Glass::Filter, false, 0xff60a020),
            (Glass::Filter, true, 0xff20a060),
            (Glass::Canvas, false, 0xff7fbf3f),
            (Glass::Canvas, true, 0xff048444),
        ] {
            let surface = Surface {
                dark,
                backdrop: None,
            };
            let frame = paint_native(&host.view(), surface, &mut Presenter(glass)).frame;
            assert_eq!(frame.pixel(0, 0), Some(0xff008000));
            assert_eq!(frame.pixel(1, 1), Some(expected));
            assert_eq!(frame.pixel(22, 18), Some(expected));
        }
    }

    #[test]
    fn seeded_ignores_empty_cells_at_a_rounded_parent_clip() {
        let source = r##"component App
  view
    column width=192 height=192 background-color="#000000"
      column position="absolute" width=24 height=24 testId="outside"
      column position="absolute" left=28 top=28 width=1 height=1 background-color="#ffffff"
      column position="absolute" width=192 height=192 border-radius=96 overflow="hidden"
        column width=192 height=192 backgroundMaterial="glass"
"##;
        let host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (192, 192)).unwrap();
        let surface = Surface {
            backdrop: Some(host.find("outside").unwrap()),
            dark: false,
        };
        // The corner cell lies outside the circle. The white dot just inside
        // the next cell should disappear into black, even beside that empty cell.
        let view = host.view();
        assert_eq!(
            exact_linux::paint::paint(&view).frame.pixel(28, 28),
            Some(0xffffffff)
        );
        let frame = paint_native(&view, surface, &mut Presenter(Glass::Filter)).frame;
        assert_eq!(frame.pixel(23, 23), Some(0));
        assert_eq!(frame.pixel(28, 28), Some(0xff000000));
    }

    #[test]
    fn seeded_clipping_one_more_pixel_keeps_the_visible_glass_cells_in_place() {
        let render = |left: i32| {
            let source = format!(
                r##"component App
  view
    column width=72 height=24 overflow="hidden"
      column position="absolute" left={left} width=72 height=24 background-color="#000000"
        column position="absolute" left=48 width=24 height=24 background-color="#ffffff"
        column position="absolute" width=72 height=24 backgroundMaterial="glass"
"##
            );
            let host =
                Host::boot(contract::compile(&source).unwrap(), "/", (), (), (72, 24)).unwrap();
            let surface = Surface::default();
            let frame = paint_native(&host.view(), surface, &mut Presenter(Glass::Filter)).frame;
            [36, 47, 48, 59].map(|x| frame.pixel(left + x, 12).unwrap() & 255)
        };
        // Moving the first cell out of view leaves two complete cells.
        let edge = render(-24);
        assert!(edge[1] > 64 && edge[2] < 192);
        assert_eq!(render(-23), edge);
    }
}

#[test]
#[cfg(not(feature = "native-fields"))]
fn bare_search_keeps_its_text_and_caret_on_the_authored_ground() {
    use exact_linux::paint::{paint_native, Surface, View};
    use std::collections::HashMap;

    let source = r##"component App:
  view:
    column testId="ground" background-color="#2468ac":
      input testId="query" type="search" appearance="none" aria-label="Search" width=120 height=32 background-color="transparent" border-width=0 color="white"
      input testId="locked" disabled=true aria-label="Locked" width=120 height=32
      input testId="hint" disabled=true placeholder="Soon" appearance="none" aria-label="Hint" width=120 height=32 background-color="#202020" border-width=0
        ::placeholder
          color="#cccccc"
      input testId="faded" disabled=true appearance="none" aria-label="Faded" width=120 height=32 background-color="#999999" border-width=0 color="white"
"##;
    let host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (120, 128)).unwrap();
    let query = host.find("query").unwrap();
    let typed = HashMap::from([
        (query, "Hi".into()),
        (host.find("locked").unwrap(), "fixed".into()),
        (host.find("faded").unwrap(), "fixed".into()),
    ]);
    let mut view = View {
        typed: &typed,
        ..host.view()
    };
    let fallback = |view: &View<'_>| paint_native(view, Surface::default(), &mut |_, _, _| false);
    let idle = fallback(&view);
    assert_eq!(idle.frame.pixel(0, 8), Some(0xff24_68ac));
    assert!(idle.frame.pixels[..120 * 32].contains(&0xffff_ffff));
    assert_eq!(idle.frame.pixel(0, 40), Some(0xff99_9999));
    for y in [40, 72, 104] {
        assert_eq!(
            idle.frame.pixel(110, y),
            Some(0xffcc_cccc),
            "readable at {y}"
        );
        let mut inside = (y - 4..y + 16).flat_map(|y| (5..60).map(move |x| (x, y)));
        assert!(
            inside.any(|(x, y)| idle.frame.pixel(x, y) == Some(0xff99_9999)),
            "text at {y}"
        );
    }
    view.focus = Some(query);
    view.caret = Some(query);
    let surface = Surface {
        backdrop: host.find("ground"),
        dark: false,
    };
    let editing = paint_native(&view, surface, &mut |_, _, _| false);
    assert_eq!(editing.controls, idle.controls);
    assert_eq!(editing.frame.pixel(0, 8), Some(0xffff_ffff));
    let caret = 5 + exact_linux::font::width("Hi") as i32;
    assert_eq!(editing.frame.pixel(caret, 16), Some(0xffff_ffff));
}

#[test]
#[cfg(not(feature = "native-fields"))]
fn a_framed_field_keeps_the_ink_of_its_own_ground_without_a_label_painter() {
    use exact_linux::paint::{paint, paint_native, Surface, View};
    use std::collections::HashMap;

    let source = r##"component App:
  view:
    column:
      input testId="typed" aria-label="Typed" width=120 height=32 color="white"
      input placeholder="Soon" aria-label="Hint" width=120 height=32:
        ::placeholder:
          color="white"
"##;
    let host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (120, 64)).unwrap();
    let typed = HashMap::from([(host.find("typed").unwrap(), "Hi".into())]);
    let view = View {
        typed: &typed,
        ..host.view()
    };
    let declined = paint_native(&view, Surface::default(), &mut |_, _, _| false);
    assert!(declined.frame == paint(&view).frame);
}

#[test]
#[cfg(not(feature = "native-fields"))]
fn seeded_a_plain_field_keeps_its_text_inside_its_padding() {
    use exact_linux::frame::{Clip, SQUARE};
    use exact_linux::paint::{paint, paint_native, Label, Native, Quad, Surface, View, INK};
    use exact_linux::{font, Frame, Rect};
    use std::collections::HashMap;

    let rect = |x: i32, y: i32, w: i32, h: i32| Rect::snap(x as f32, y as f32, w as f32, h as f32);
    struct Labels(Vec<Rect>);
    impl Native for Labels {
        fn label(
            &mut self,
            _: &View<'_>,
            _: &mut Frame,
            label: Label<'_>,
            _: &mut Option<&mut Vec<Quad>>,
        ) -> bool {
            self.0.push(label.rect);
            true
        }
    }
    let bare = r#"appearance="none" background-color="transparent" border-width=0"#;
    // The box of the text in a field of 120 by 40, without and with the frame that the
    // painter draws. That frame takes a pixel on each side.
    let plain = rect(4, 1, 112, 38);
    for (styles, inside, framed) in [
        ("", plain, plain),
        ("padding=0", rect(0, 0, 120, 40), rect(1, 1, 118, 38)),
        (
            r#"padding="10px 30px 2px 20px""#,
            rect(20, 10, 70, 28),
            rect(20, 10, 70, 28),
        ),
        (
            r##"padding=5 border="3px solid #000000""##,
            rect(8, 8, 104, 24),
            rect(8, 8, 104, 24),
        ),
    ] {
        let own = if styles.contains("border") { "" } else { bare };
        let source = format!(
            r#"component App:
  view:
    column width=120 height=80:
      input testId="field" aria-label="Field" width=120 height=40 box-sizing="border-box" {styles}
      input testId="own" aria-label="Own" width=120 height=40 box-sizing="border-box" {styles} {own}
"#
        );
        let plan = contract::compile(&source).unwrap();
        let host = Host::boot(plan, "/", (), (), (120, 80)).unwrap();
        let field = host.find("field").unwrap();
        let empty = paint(&host.view()).frame;
        for (text, caret) in [("Hi", None), ("Hi", Some(field)), ("Wide words here", None)] {
            let mut expected = empty.clone();
            let clip = Clip::to(framed);
            let top = framed.y + (framed.h - font::LINE as i32) / 2;
            expected.text(text, framed.x, top, 1, clip, INK);
            if caret.is_some() {
                let x = framed.x + font::width(text) as i32 + 1;
                expected.fill(rect(x, top + 1, 1, 16), SQUARE, clip, INK);
            }
            let typed = HashMap::from([(field, text.to_string())]);
            let view = View {
                typed: &typed,
                caret,
                ..host.view()
            };
            assert!(
                paint(&view).frame == expected,
                "{styles}: {text}, {caret:?}"
            );
        }
        let mut labels = Labels(Vec::new());
        paint_native(&host.view(), Surface::default(), &mut labels);
        let below = |r: Rect| rect(r.x, r.y + 40, r.w, r.h);
        let own = if own.is_empty() { framed } else { inside };
        assert_eq!(labels.0, [framed, below(own)], "{styles}");
    }
}

#[test]
fn a_host_that_lays_the_backdrop_itself_gets_a_clear_page() {
    use exact_linux::paint::{paint_native, Native, Surface, SCRIM};

    struct Layers(bool);
    impl Native for Layers {
        fn veils(&self) -> bool {
            self.0
        }
    }

    let page = |rows: &str| {
        let source = format!(
            r##"component App:
  view:
    column width="100%" height="100%" background-color="#ff0000":
      button "Ask" command="show-modal" commandfor="sure" autofocus=true
      dialog id="sure" width=40 height=20 aria-label="Sure":
{rows}        text "Sure?"
"##
        );
        let plan = contract::compile(&source).unwrap();
        let mut host = Host::boot(plan, "/", (), (), (160, 120)).unwrap();
        host.frame().unwrap();
        host.pointer_down(4., 4.).unwrap();
        host.pointer_up(4., 4.).unwrap();
        host.frame().unwrap();
        [false, true].map(|layers| {
            let painted = paint_native(&host.view(), Surface::default(), &mut Layers(layers));
            *painted.frame.pixels.last().unwrap()
        })
    };
    let over_red = |rgba: u32| {
        let alpha = rgba & 255;
        let mix = |shift: u32, below: u32| {
            (((rgba >> shift) & 255) * alpha + below * (255 - alpha) + 127) / 255
        };
        0xff00_0000 | mix(24, 255) << 16 | mix(16, 0) << 8 | mix(8, 0)
    };
    let backdrop = "        ::backdrop:\n          background-color=\"#0000ff80\"\n";
    assert_eq!(page(backdrop), [over_red(0x0000_ff80), 0xffff_0000]);
    assert_eq!(page(""), [over_red(SCRIM); 2]);
}

/// Recording labels between the things that only the CPU draws changes no pixel.
#[test]
fn seeded_a_painter_that_records_throughout_keeps_the_paint_order() {
    use exact_linux::frame::{Clip, Grid, SQUARE};
    use exact_linux::paint::{Label, Native, Quad, View};
    use exact_linux::Frame;

    #[derive(Default)]
    struct Painter {
        records: bool,
        pending: Vec<(usize, exact_linux::Rect, Clip, u32)>,
        together: Vec<usize>,
    }
    impl Native for Painter {
        fn label(
            &mut self,
            _: &View<'_>,
            frame: &mut Frame,
            label: Label<'_>,
            batch: &mut Option<&mut Vec<Quad>>,
        ) -> bool {
            let (rect, clip) = (Grid::ONE.rect(label.rect), Grid::ONE.clip(label.clip));
            match batch {
                Some(quads) => self.pending.push((quads.len(), rect, clip, label.ink)),
                None => frame.fill(rect, SQUARE, clip, label.ink),
            }
            true
        }

        fn records(&self) -> bool {
            self.records
        }

        fn replay(&mut self, frame: &mut Frame, quads: &[Quad]) {
            let labels = std::mem::take(&mut self.pending);
            if !labels.is_empty() {
                self.together.push(labels.len());
            }
            let mut start = 0;
            for (at, rect, clip, ink) in labels {
                quads[start..at].iter().for_each(|q| q.rasterize(frame));
                frame.fill(rect, SQUARE, clip, ink);
                start = at;
            }
            quads[start..].iter().for_each(|q| q.rasterize(frame));
        }
    }

    let source = r##"component App:
  view:
    column width=160 height=200 background-color="#ffeedd":
      text "One" color="#aa000080"
      column background-color="#00aa0080":
        text "Two" color="#0000aa80"
      column border="2px solid #112233" background-color="#ffffff80":
        text "Three"
      button "Four"
      column border-radius=9 overflow="hidden":
        column height=20 background-color="#aa00aa80":
          text "Five" color="#00000080"
      text "Six" color="#00aaaa80"
      column position="absolute" left=4 top=2 width=60 height=150 background-color="#33333380":
        text "Seven" color="#ffffff80"
"##;
    let mut host = Host::boot(contract::compile(source).unwrap(), "/", (), (), (160, 200)).unwrap();
    for dark in [false, true] {
        host.set_dark(dark);
        let still = |_: u32| Default::default();
        let mut quads = Vec::new();
        let at_once = host.stage_native(Vec::new(), &mut Painter::default(), still);
        let mut painter = Painter {
            records: true,
            ..Default::default()
        };
        let batch = Some(&mut quads);
        let recorded = host.stage_native_layers::<false>(Vec::new(), &mut painter, batch, still);
        assert!(recorded.frame == at_once.frame, "dark {dark}");
        assert!(quads.is_empty() && painter.pending.is_empty());
        // It records again after each border, control and rounded clip.
        assert_eq!(painter.together.iter().sum::<usize>(), 7);
        assert!(painter.together.len() > 1 && painter.together.iter().any(|&n| n > 1));
    }
}
