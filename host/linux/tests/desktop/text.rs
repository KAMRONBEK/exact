use super::*;
use exact_scene::text::{
    AxisOffer, Measurement, Paragraph, ResolvedStyle, StyledPlatform, TextRun,
};

#[test]
fn seeded_letter_spacing_fits_at_the_reported_width() {
    let font = Font {
        row: 36.,
        edges: 0.,
        slider: 0.,
        round: true,
        theme: Some(pango::FontDescription::from_string("Sans 10")),
    }
    .measurer();
    for (spacing, clamp) in [0.0, 0.8, 1., 2.5]
        .into_iter()
        .flat_map(|spacing| [0, 1, 2].map(|clamp| (spacing, clamp)))
    {
        let style = ResolvedStyle {
            font_size: 12.,
            font_weight: 700,
            letter_spacing: spacing,
            ..ResolvedStyle::initial()
        };
        let runs = [TextRun::new("Matches", style)];
        let mut paragraph = Paragraph::initial(style);
        paragraph.line_clamp = clamp;
        let measure = |width| {
            font.measure(&Measurement {
                runs: &runs,
                paragraph: paragraph.clone(),
                width,
                height: AxisOffer::MaxContent,
                exclusions: &[],
                atoms: Default::default(),
            })
        };
        let natural = measure(AxisOffer::MaxContent);
        let roomy = measure(AxisOffer::Definite(300.));
        assert_eq!(roomy.width, natural.width);
        let offered = measure(AxisOffer::Definite(natural.width));
        assert_eq!(
            offered, natural,
            "spacing {spacing}, clamp {clamp}, width {}",
            natural.width
        );
        let half = measure(AxisOffer::Definite(natural.width / 2.));
        assert_eq!(half.height > natural.height, clamp != 1);
    }
}

#[test]
fn only_balance_narrows_a_wrapped_paragraph() {
    use exact_schema::TextWrapStyle::{Auto, Balance, Pretty};
    let font = Font {
        row: 36.,
        edges: 0.,
        slider: 0.,
        round: true,
        theme: Some(pango::FontDescription::from_string("Sans 10")),
    }
    .measurer();
    let style = ResolvedStyle::initial();
    let measure = |text, text_wrap_style, width| {
        font.measure(&Measurement {
            runs: &[TextRun::new(text, style)],
            paragraph: Paragraph {
                text_wrap_style,
                ..Paragraph::initial(style)
            },
            width,
            height: AxisOffer::MaxContent,
            exclusions: &[],
            atoms: Default::default(),
        })
    };
    // Five words in the room of four break after the fourth, or after the third when balanced.
    let room = measure("word word word word", Auto, AxisOffer::MaxContent).width;
    let measure = |wrap| measure("word word word word word", wrap, AxisOffer::Definite(room));
    let ordinary = measure(Auto);
    assert_eq!(measure(Pretty), ordinary);
    let balanced = measure(Balance);
    assert_eq!(balanced.height, ordinary.height);
    assert!(balanced.width < ordinary.width);
}

#[test]
fn seeded_label_measurements_follow_the_run_and_font_context() {
    let font = Font {
        row: 36.,
        edges: 0.,
        slider: 0.,
        round: true,
        theme: Some(pango::FontDescription::from_string("Sans 10")),
    }
    .prepare(&list_plan("list virtualized=true estimated-item-height=24"))
    .unwrap();
    let style = ResolvedStyle {
        font_size: 16.,
        ..ResolvedStyle::initial()
    };
    let runs = [TextRun::new("Résumé 中文", style)];
    let mut request = Measurement {
        runs: &runs,
        paragraph: Paragraph::initial(style),
        width: AxisOffer::MaxContent,
        height: AxisOffer::MaxContent,
        exclusions: &[],
        atoms: Default::default(),
    };
    let misses = Cell::new(0);
    let check = |m: &Measurement<'_>, hit: bool| {
        misses.set(0);
        let fresh = font.layout(m, 24.);
        let measured = font.label(m, || {
            misses.set(misses.get() + 1);
            fresh
        });
        assert_eq!(measured, fresh);
        assert_eq!(misses.get() == 0, hit, "unexpected reuse for {m:?}");
    };
    font.measure_field(&request);
    let labels = font.labels.as_ref().unwrap();
    assert!(labels.borrow().pages.iter().all(HashMap::is_empty));
    assert_eq!(font.measure(&request), font.layout(&request, 24.));
    check(&request, true);
    assert_eq!(
        font.measure_field(&request),
        font.layout(&request, font.row)
    );
    request.width = AxisOffer::MinContent;
    check(&request, false);
    check(&request, true);
    request.width = AxisOffer::Definite(45.);
    check(&request, false);
    check(&request, true);
    request.width = AxisOffer::Definite(45.25);
    check(&request, false);
    check(&request, true);
    request.width = AxisOffer::Definite(45.);
    check(&request, false);
    request.width = AxisOffer::MaxContent;
    check(&request, true);
    request.height = AxisOffer::Definite(24.);
    check(&request, false);
    request.height = AxisOffer::MaxContent;
    request.atoms.kinds = "a";
    check(&request, false);
    request.atoms = Default::default();
    request.exclusions = &[()];
    check(&request, false);
    request.exclusions = &[];
    let mut padded = runs.clone();
    padded[0].edges.start = 5.;
    request.runs = &padded;
    check(&request, false);
    request.runs = &runs;
    check(&request, true);
    font.context.changed();
    check(&request, false);
    check(&request, true);
    font.context.font_map().unwrap().changed();
    check(&request, false);
    check(&request, true);
    request.paragraph.line_clamp = 1;
    check(&request, false);
    let mut heavier = runs.clone();
    heavier[0].style.font_weight = 800;
    request.runs = &heavier;
    check(&request, false);
    check(&request, true);
    let mut japanese = heavier.clone();
    japanese[0].style.language = exact_schema::Language::parse("ja");
    request.runs = &japanese;
    check(&request, false);
    check(&request, true);
    request.runs = &heavier;
    check(&request, false);
    let split = [TextRun::new("Résumé ", style), TextRun::new("中文", style)];
    request.runs = &split;
    check(&request, false);
    check(&request, false);
    let long = [TextRun::new("é".repeat(65), style)];
    request.runs = &long;
    check(&request, false);
    check(&request, false);
    request.runs = &heavier;
    let row = |n| {
        let item = [TextRun::new(format!("Row {n}"), style)];
        check(
            &Measurement {
                runs: &item,
                ..request.clone()
            },
            false,
        );
    };
    row(0);
    row(1);
    {
        let cache = labels.borrow();
        let rows = &cache.pages[0];
        assert!(Rc::ptr_eq(&rows["Row 0"].key, &rows["Row 1"].key));
    }
    for n in 2..512 {
        row(n);
    }
    check(&request, true);
    for n in 512..1024 {
        row(n);
    }
    check(&request, false);
}

fn list_plan(container: &str) -> exact_plan::Plan {
    contract::compile(&format!(
        "component App:\n  view:\n    {container} height=96 width=120:\n      for i in [1, 2] key=i:\n        text(`Count ${{i}}`)\n"
    ))
    .unwrap()
}

#[test]
fn seeded_label_measurements_require_a_virtual_list() {
    let font = Font {
        row: 36.,
        edges: 0.,
        slider: 0.,
        round: true,
        theme: Some(pango::FontDescription::from_string("Sans 10")),
    };
    let style = ResolvedStyle::initial();
    let runs = [TextRun::new("Count 1", style)];
    let request = Measurement {
        runs: &runs,
        paragraph: Paragraph::initial(style),
        width: AxisOffer::MaxContent,
        height: AxisOffer::MaxContent,
        exclusions: &[],
        atoms: Default::default(),
    };
    for (container, reuse) in [
        ("scroll", false),
        ("list virtualized=false", false),
        ("list virtualized=true estimated-item-height=24", true),
    ] {
        let plan = list_plan(container);
        let worker = font.prepare(&plan).unwrap();
        assert_eq!(worker.labels.is_some(), reuse);
        let shaped = worker.measure(&request);
        let hit = Cell::new(true);
        assert_eq!(
            worker.label(&request, || {
                hit.set(false);
                shaped
            }),
            shaped
        );
        assert_eq!(hit.get(), reuse, "{container}");
    }
}

#[cfg(feature = "origin")]
#[test]
fn seeded_label_measurements_follow_the_selected_collection() {
    use exact_engine_origin::CollectionLinks;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/notes/fixtures/local/app.contract");
    let font = Font {
        row: 36.,
        edges: 0.,
        slider: 0.,
        round: true,
        theme: None,
    };
    let style = ResolvedStyle::initial();
    let runs = [TextRun::new("Shopping list", style)];
    let request = Measurement {
        runs: &runs,
        paragraph: Paragraph::initial(style),
        width: AxisOffer::MaxContent,
        height: AxisOffer::MaxContent,
        exclusions: &[],
        atoms: Default::default(),
    };
    let app = contract::compile_path_collection_mapped(&path).unwrap();
    let links = CollectionLinks::for_admitted_plan(&app.plan);
    let next = links
        .decode(&app.envelope, exact_plan::collection::Admission::Open)
        .unwrap();
    for plan in [app.plan, next] {
        let launch = exact_origin_start::Launched {
            app_id: plan.plan().app_id.clone(),
            epoch: 1,
        };
        let mut inspected = false;
        origin::open_collecting(
            links.select(plan).unwrap(),
            1,
            &font,
            (540, 480),
            api::desktop_links(),
            launch,
            |worker| {
                inspected = true;
                let labels = worker
                    .labels
                    .as_ref()
                    .expect("virtual list needs a caption cache");
                assert!(labels.borrow().pages.iter().all(HashMap::is_empty));
                let first = worker.measure(&request);
                assert_eq!(worker.label(&request, || panic!("reshaped caption")), first);
            },
        )
        .unwrap();
        assert!(inspected);
    }
    assert!(font.for_plan(&list_plan("scroll")).labels.is_none());
}

#[test]
fn seeded_text_projection_sizes_the_leaf_and_keeps_run_order() {
    let plan = contract::compile(
        r#"component App:
  view:
    column testId="group":
      text "Résumé   中文  au départ" testId="one"
      text "  terminus  " testId="two" white-space="pre"
      text testId="hidden":
        text "nowhere " display="none"
        text "there"
"#,
    )
    .unwrap();
    let mut host: crate::Host = crate::Host::boot(plan, "/", (), (), (400, 180)).unwrap();
    host.frame().unwrap();
    let view = host.view();
    let read = |id| {
        let mut title = String::new();
        let styles = runs(
            view.snapshot,
            view.companion,
            Default::default(),
            host.find(id).unwrap(),
            &mut title,
            0,
            &mut inline::Parts::default(),
            false,
        );
        (title, styles)
    };
    let (title, first) = read("one");
    assert_eq!(title, "Résumé 中文 au départ");
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].end as usize, title.len());
    assert_eq!(first.capacity(), 1);
    assert!(title.capacity() <= "Résumé   中文  au départ".len());

    let (suffix, second) = read("two");
    assert_eq!(suffix, "  terminus  ");
    let (shown, third) = read("hidden");
    assert_eq!(shown, "there");
    let (both, together) = read("group");
    assert_eq!(both, "Résumé 中文 au départ  terminus  there");
    let mut last = second[0];
    last.end += first[0].end;
    let mut tail = third[0];
    tail.end += last.end;
    assert!(together == [first[0], last, tail]);
}

#[cfg(feature = "wayland-desktop")]
#[test]
fn seeded_first_font_on_wayland_waits_for_the_actual_run() {
    let font = direct::font(None);
    assert!(
        font.theme.is_none(),
        "direct windows have no theme face to preload"
    );
    let plan = list_plan("list virtualized=true estimated-item-height=24");
    let direct = font.prepare(&plan).unwrap();
    let face = pango::FontDescription::from_string("Sans 10");
    assert_eq!(direct.context.font_description(), Some(face.clone()));
    assert!(direct.context.is_round_glyph_positions());
    assert!(direct.labels.is_some());
    let themed = Font {
        theme: Some(face),
        ..font
    }
    .prepare(&plan)
    .unwrap();
    let style = ResolvedStyle {
        font_size: 16.,
        ..ResolvedStyle::initial()
    };
    for name in ["Guest 9", "Zürich", "日本語"] {
        let runs = [TextRun::new(name, style)];
        let request = Measurement {
            runs: &runs,
            paragraph: Paragraph::initial(style),
            width: AxisOffer::MaxContent,
            height: AxisOffer::MaxContent,
            exclusions: &[],
            atoms: Default::default(),
        };
        assert_eq!(direct.measure(&request), themed.measure(&request));
    }
}

#[test]
fn a_text_has_the_glyphs_that_pango_picks_for_its_language() {
    let plan = contract::compile(
        r#"component App:
  view:
    column lang="ja":
      text "骨" testId="ja"
      text "骨" testId="zh-hans" lang="zh-Hans"
      text "骨" testId="cleared" lang=""
"#,
    )
    .unwrap();
    let mut host: crate::Host = crate::Host::boot(plan, "/", (), (), (400, 180)).unwrap();
    host.frame().unwrap();
    let view = host.view();
    let unspecified = pango::Language::default().to_string();
    // The face, the glyph and the language of the only character.
    let shaped = |context: &pango::Context, attributes: &pango::AttrList| {
        let layout = pango::Layout::new(context);
        layout.set_text("骨");
        layout.set_attributes(Some(attributes));
        let run = layout.line_readonly(0).unwrap().runs()[0].clone();
        let item = run.item();
        let face = item.analysis().font().describe().to_string();
        let glyph = run.glyph_string().glyph_info()[0].glyph();
        (face, glyph, item.analysis().language().to_string())
    };
    for (id, tag) in [
        ("ja", "ja"),
        ("zh-hans", "zh-hans"),
        ("cleared", &unspecified),
    ] {
        let node = host.find(id).unwrap();
        let mut title = String::new();
        let palette = Default::default();
        let [run] = runs(
            view.snapshot,
            view.companion,
            palette,
            node,
            &mut title,
            0,
            &mut inline::Parts::default(),
            false,
        )[..] else {
            panic!("{id} has one run");
        };
        let measurer = || {
            Font {
                row: 36.,
                edges: 0.,
                slider: 0.,
                round: true,
                theme: Some(pango::FontDescription::from_string("Sans 10")),
            }
            .measurer()
        };
        let native = measurer();
        native
            .context
            .set_language(Some(&pango::Language::from_string(tag)));
        let size = pango::AttrList::new();
        size.insert(pango::AttrSize::new_size_absolute(units(run.face.size)));
        let shown = shaped(&measurer().context, &run.attributes());
        assert_eq!(shown, shaped(&native.context, &size), "{id}");
        assert_eq!(shown.2, tag);
    }
}

#[test]
fn selectable_symbol_keeps_its_size_when_the_paragraph_wraps_in_either_direction() {
    for (prefix, word) in [("A long start", "ready"), ("התחלה ארוכה", "מוכן")] {
        let plan = contract::compile(&format!(
            r#"component App:
  view:
    text testId="line" user-select="text":
      text "{prefix} "
      text:
        image "symbol:star" width=12 height=10 aria-label="Starred"
        text "{word}"
"#
        ))
        .unwrap();
        let font = Font {
            row: 24.,
            edges: 0.,
            slider: 0.,
            round: true,
            theme: None,
        }
        .measurer();
        let context = font.context.clone();
        let mut host: crate::Host = crate::Host::boot_measured(
            plan,
            "/",
            (),
            (),
            (320, 200),
            api::desktop_links(),
            Box::new(font),
        )
        .unwrap();
        host.frame().unwrap();
        let view = host.view();
        let mut title = String::new();
        let mut parts = inline::Parts::default();
        let styles = runs(
            view.snapshot,
            view.companion,
            Default::default(),
            host.find("line").unwrap(),
            &mut title,
            1,
            &mut parts,
            false,
        );
        let [piece] = parts.spaces.as_slice() else {
            panic!("one inline symbol")
        };
        let space = piece.space;
        assert_eq!((space.width, space.height), (12., 10.));
        assert_eq!(
            inline::copy(&title, 0..title.len(), [space.byte].into_iter()),
            format!("{prefix} {word}")
        );
        let attrs = pango::AttrList::new();
        space.apply(&attrs, &title);
        let mut at = 0;
        for run in styles {
            run.apply(&attrs, at);
            at = run.end;
        }
        let layout = pango::Layout::new(&context);
        layout.set_attributes(Some(&attrs));
        layout.set_text(&title);
        let byte = space.byte as i32;
        let first = layout.index_to_pos(byte);
        assert_eq!(first.width().abs(), units(12.));
        layout.set_width(layout.size().0 - 1);
        let wrapped = layout.index_to_pos(byte);
        assert!(wrapped.y() > first.y());
        assert_eq!(wrapped.width().abs(), units(12.));
        assert_eq!(
            layout.index_to_line_x(byte, false).0,
            layout.index_to_line_x(byte + JOIN.len() as i32, false).0
        );
    }
}

#[test]
fn a_padded_run_collapses_the_spaces_around_it_and_fits_its_box() {
    for (elements, shown) in [
        (
            r#"text "one "|text "two " padding="0 4px"|text " three""#,
            "one two three",
        ),
        (
            r#"text "one "|text " two" padding="0 4px"|text " three""#,
            "one two three",
        ),
        (r#"text "one"|text " two" padding="0 4px""#, "one two"),
        (r#"text "one "|text "two " padding="0 4px""#, "one two"),
        (
            r#"text "one "|text "two " padding="0 4px"|text " ""#,
            "one two",
        ),
    ] {
        let source_runs: String = elements
            .split('|')
            .map(|run| format!("        {run}\n"))
            .collect();
        let source = format!(
            "component App:\n  view:\n    column align-items=\"start\":\n      text testId=\"line\" font-size=16:\n{source_runs}"
        );
        let font = Font {
            row: 24.,
            edges: 0.,
            slider: 0.,
            round: true,
            theme: None,
        }
        .measurer();
        let context = font.context.clone();
        let mut host: crate::Host = crate::Host::boot_measured(
            contract::compile(&source).unwrap(),
            "/",
            (),
            (),
            (320, 200),
            api::desktop_links(),
            Box::new(font),
        )
        .unwrap();
        host.frame().unwrap();
        let (view, node) = (host.view(), host.find("line").unwrap());
        let (mut title, mut parts) = (String::new(), inline::Parts::default());
        let palette = Default::default();
        let styles = super::runs(
            view.snapshot,
            view.companion,
            palette,
            node,
            &mut title,
            1,
            &mut parts,
            false,
        );
        let signs = parts.spaces.iter().map(|p| p.space.byte);
        assert_eq!(
            inline::copy(&title, 0..title.len(), signs),
            shown,
            "{elements}"
        );
        let attrs = pango::AttrList::new();
        parts
            .spaces
            .iter()
            .for_each(|p| p.space.apply(&attrs, &title));
        let mut at = 0;
        for run in styles {
            run.apply(&attrs, at);
            at = run.end;
        }
        let layout = pango::Layout::new(&context);
        layout.set_text(&title);
        layout.set_attributes(Some(&attrs));
        let width = (layout.size().0 as f32 / pango::SCALE as f32).ceil();
        let measured = view.snapshot.item(node).unwrap().node.width;
        assert!(width <= measured, "{elements}: {width} in {measured}");
    }
}

/// What a window draws for the text named `line`, and its size with and without the styles.
struct Shown {
    title: String,
    runs: Vec<Run>,
    links: Vec<(std::ops::Range<usize>, String)>,
    drawn: (i32, i32),
    plain: (i32, i32),
    measured: (f32, f32),
}

fn shown(text: &str, wraps: bool) -> Shown {
    let source = format!(
        "component App:\n  view:\n    column align-items=\"start\" width=300:\n      {text}\n"
    );
    let font = Font {
        row: 24.,
        edges: 0.,
        slider: 0.,
        round: true,
        theme: None,
    }
    .measurer();
    let context = font.context.clone();
    let mut host: crate::Host = crate::Host::boot_measured(
        contract::compile(&source).unwrap(),
        "/",
        (),
        (),
        (320, 400),
        api::desktop_links(),
        Box::new(font),
    )
    .unwrap();
    host.frame().unwrap();
    let (view, node) = (host.view(), host.find("line").unwrap());
    let (mut title, mut parts) = (String::new(), inline::Parts::default());
    let runs = super::runs(
        view.snapshot,
        view.companion,
        Default::default(),
        node,
        &mut title,
        1,
        &mut parts,
        false,
    );
    let attrs = pango::AttrList::new();
    for space in &parts.spaces {
        space.space.apply(&attrs, &title);
    }
    let mut at = 0;
    for run in &runs {
        run.apply(&attrs, at);
        at = run.end;
    }
    let item = view.snapshot.item(node).unwrap().node;
    let size = |attrs: Option<&pango::AttrList>| {
        let layout = pango::Layout::new(&context);
        layout.set_text(&title);
        layout.set_attributes(attrs);
        if wraps {
            layout.set_wrap(pango::WrapMode::WordChar);
            layout.set_width(units(item.width));
        }
        layout.pixel_size()
    };
    let (drawn, plain) = (size(Some(&attrs)), size(None));
    Shown {
        links: parts.links,
        runs,
        drawn,
        plain,
        measured: (item.width, item.height),
        title,
    }
}

#[test]
fn a_markdown_text_keeps_its_lines_styles_and_links_in_the_box_that_it_measured() {
    let text = shown(
        r##"text "# Heading\n\nA **bold** and *sloped* and ~~gone~~ [a & b](https://example.test/?a&b) [path](/here).\n\n- One\n- `Two`" markup="markdown" user-select="text" font-size=16 testId="line""##,
        true,
    );
    assert_eq!(
        text.title,
        "Heading\n\nA bold and sloped and gone a & b path.\n\n• One\n• Two"
    );
    let run = |word: &str| {
        let at = text.title.find(word).unwrap() as u32;
        *text.runs.iter().find(|run| run.end > at).unwrap()
    };
    let style = |word: &str| {
        let run = run(word);
        (run.face.size, run.face.weight, run.decoration, run.italic)
    };
    let (size, weight, ..) = style("A ");
    assert_eq!(size, 16.);
    assert_eq!(style("Heading"), (16. * 1.6, 700, 0, false));
    assert_eq!(style("bold"), (16., 700, 0, false));
    assert_eq!(style("sloped"), (16., weight, 0, true));
    assert_eq!(style("gone"), (16., weight, 2, false));
    assert_eq!((run("Two").face.family, run("One").face.family), (6, 0));
    let [(range, address)] = text.links.as_slice() else {
        panic!("only a web address is a link")
    };
    assert_eq!(
        (&text.title[range.clone()], address.as_str()),
        ("a & b", "https://example.test/?a&b")
    );
    assert_eq!(
        linked("<x> a & b", &[(4..9, address.clone())]),
        "&lt;x&gt; <a href=\"https://example.test/?a&amp;b\">a &amp; b</a>"
    );
    assert_eq!(text.drawn.1 as f32, text.measured.1);
    assert_ne!(text.plain.1 as f32, text.measured.1);
}

#[test]
fn a_markdown_text_keeps_the_spaces_and_lines_that_it_measured() {
    for space in ["nowrap", "pre-line", "normal"] {
        let text = shown(
            &format!(
                r#"text "A   **bold**   line\n\ntwo [ ](https://example.test)" markup="markdown" white-space="{space}" font-size=16 testId="line""#
            ),
            space != "nowrap",
        );
        assert_eq!(text.title, "A   bold   line\n\ntwo  ", "{space}");
        let end = text.title.len();
        assert_eq!(text.links[0].0, end - 1..end, "{space}");
        let (width, height) = text.drawn;
        assert_eq!((width as f32, height as f32), text.measured, "{space}");
    }
}

#[test]
fn a_markdown_link_with_several_styles_is_one_link_and_its_neighbour_another() {
    let text = shown(
        r#"text "😀 [One *more* `kind`](https://example.test)[Two](https://example.test) <https://example.test><https://example.test>" markup="markdown" testId="line""#,
        true,
    );
    let links: Vec<_> = text
        .links
        .iter()
        .map(|(at, _)| &text.title[at.clone()])
        .collect();
    let address = "https://example.test";
    assert_eq!(links, ["One more kind", "Two", address, address]);
}

#[test]
fn a_markdown_run_inside_a_text_stays_plain_and_keeps_its_padding() {
    let text = shown(
        r##"text testId="line":
        text "Before "
        text "# A [link](https://example.test)" markup="markdown" padding="0 20px"
        text " after""##,
        true,
    );
    assert_eq!(text.title, "Before \u{2060}A link\u{2060} after");
    assert_eq!((text.runs.len(), text.links.len()), (3, 0));
    assert!(text.drawn.0 as f32 <= text.measured.0);
}

#[test]
fn a_soft_hyphen_breaks_the_lines_that_it_breaks_when_measured() {
    for (hyphens, shy) in [("none", '\u{34f}'), ("manual", '\u{ad}')] {
        let style = format!(r#"hyphens="{hyphens}" width=110 font-size=16 testId="line""#);
        let words = "one extra\u{ad}ordinary one";
        let heights = [
            format!(r#"text "{words}" {style}"#),
            format!(r#"text "{words}" markup="markdown" {style}"#),
            format!("text {style}:\n        text \"{words}\""),
        ]
        .map(|text| {
            let text = shown(&text, true);
            assert_eq!(text.drawn.1 as f32, text.measured.1, "{hyphens}");
            assert_eq!(text.title, words.replace('\u{ad}', &shy.to_string()));
            text.drawn.1
        });
        let one = shown(r#"text "one" font-size=16 testId="line""#, true)
            .drawn
            .1;
        let lines = if hyphens == "none" { 3 } else { 2 };
        assert_eq!(heights, [lines * one; 3], "{hyphens}");
    }
}
