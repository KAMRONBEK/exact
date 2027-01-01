#![cfg(exact_native)]
//! A windowed list's placement requests in the scene (`Table::ScrollPlacement`,
//! LLP 1172.002.001): published before a revision, retired by the host's answer.
use exact_core_engine::{CoreEngine, HostInputs};
use exact_engine_api::*;
use exact_scene::{Phase, ScrollPlacement, Snapshot};

struct Fixed;
impl StyledPlatform for Fixed {
    fn measure(&self, _: &exact_scene::text::Measurement<'_>) -> Metrics {
        Metrics::new(40., 16., 12.)
    }
}

/// `count` 40-point rows in a 200-point port: twenty end at 600, two hundred at
/// 7800. Row 180 grows by 20 points once a row is added to two hundred.
fn source(options: &str, count: usize) -> String {
    page_source(options, count, 76, 1)
}

fn page_source(options: &str, count: usize, prepend: usize, append: usize) -> String {
    format!(
        r#"component App
  state count = {count}
  state before = 0
  action jump
    scrollIntoView("feed", 0, block="start")
  action add
    count = count + {append}
  action prepend
    before = before + 2
  action page
    before = {prepend} - before
  view
    column width="100%" height="100%"
      button testId="jump" press=jump
        text "Jump"
      button testId="add" press=add
        text "Add"
      button testId="prepend" press=prepend
        text "Prepend"
      button testId="page" press=page
        text "Toggle page"
      list id="feed" virtualized=true listStyle="none" estimated-item-height=40 testId="list" width="100%" height=200 {options}
        for i in range(before + count) key=i - before
          row testId=`item-${{i}}` width="100%" height=(i == 180 && count > 200 ? 60 : 40)
            text `Row ${{i}}` font-size=16
"#
    )
}

struct Lab {
    engine: CoreEngine,
    snapshot: Snapshot,
    list: u32,
}

impl Lab {
    fn boot(options: &str) -> Self {
        Self::boot_with(options, 20, Some(0.))
    }

    /// Two hundred rows: the end is at 7800.
    fn long(options: &str) -> Self {
        Self::boot_with(options, 200, Some(0.))
    }

    /// `pixel` is the host's points per physical pixel, zero when unknown; a
    /// host that does not place lists passes none.
    fn boot_with(options: &str, count: usize, pixel: Option<f64>) -> Self {
        Self::from_source(&source(options, count), pixel)
    }

    fn from_source(source: &str, pixel: Option<f64>) -> Self {
        Self::with_screen(source, pixel, 400.)
    }

    fn with_screen(source: &str, pixel: Option<f64>, screen: f32) -> Self {
        let plan = contract::compile(source).unwrap();
        assert!(exact_core_link::admit(&plan).unwrap().missing.is_empty());
        let host = HostInputs {
            viewport: Viewport {
                width: 320.,
                height: screen,
                font: 16.,
            },
            platform: Box::new(Fixed),
            column: exact_kernel_style::style::metrics::Column::Ios,
        };
        let mut engine = CoreEngine::new(&plan, 1, host).unwrap();
        engine.set_list_placement(pixel.is_some(), pixel.unwrap_or(0.));
        engine.open("/").unwrap();
        let mut lab = Self {
            engine,
            snapshot: Snapshot::default(),
            list: 0,
        };
        lab.take();
        lab.list = lab.find("list");
        lab
    }

    #[cfg(any(target_os = "ios", exact_host_appkit))]
    fn commands(&mut self) -> Vec<exact_core_engine::HostCommand> {
        let h = self.snapshot.header;
        let mut commands = self
            .engine
            .take_acknowledged_host_commands(Acknowledgement::new(
                h.session,
                h.revision,
                h.generation,
            ));
        commands.extend(self.engine.take_host_commands());
        commands
    }

    fn find(&mut self, test_id: &str) -> u32 {
        let Ok(Answered::Node(Some(node))) = self.engine.sync(Question::Find {
            test_id: test_id.into(),
        }) else {
            panic!("no node `{test_id}`");
        };
        node
    }

    fn take(&mut self) -> Option<Revision> {
        let revision = self.engine.take_revision().unwrap()?;
        self.present(&revision);
        Some(revision)
    }

    fn present(&mut self, revision: &Revision) {
        self.snapshot.apply(revision).unwrap();
        let h = revision.header;
        assert_eq!(
            self.engine
                .acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
            Verdict::Accepted
        );
    }

    fn row(&self) -> Option<ScrollPlacement> {
        self.snapshot
            .row::<ScrollPlacement>(self.list)
            .map(|(row, _)| *row)
    }

    fn target(&self) -> exact_scene::Target {
        let h = self.snapshot.header;
        let item = self.snapshot.item(self.list).expect("list node");
        exact_scene::Target::new(h.revision, self.list, item.node.generation)
    }

    fn press(&mut self, test_id: &str) {
        self.run_press(test_id);
        self.take();
    }

    fn run_press(&mut self, test_id: &str) {
        let node = self.find(test_id);
        assert_eq!(self.engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(self.engine.run(), Verdict::Accepted);
    }

    /// A drag or its deceleration, then rest at `offset`.
    fn drag_to(&mut self, offset: f64, maximum: f64) {
        for live in [true, false] {
            self.engine.set_scroll_interactive(live);
            self.scroll(offset, maximum);
        }
    }

    fn scroll(&mut self, offset: f64, maximum: f64) {
        let h = self.snapshot.header;
        let (record, value) = scroll_observation(
            h.session,
            h.generation,
            self.target(),
            offset,
            maximum,
            false,
        );
        assert_eq!(
            self.engine.post(Event::Observed { record, value }),
            Verdict::Queued
        );
        assert_eq!(self.engine.run(), Verdict::Accepted);
        self.take();
    }

    /// The input epoch the host reports when a gesture begins, and again when it rests.
    fn notice(&mut self, epoch: u32, offset: f64) {
        let h = self.snapshot.header;
        let (record, value) = placement_observation(
            h.session,
            h.generation,
            self.target(),
            [0, epoch, 0],
            0.,
            offset,
            false,
        );
        assert_eq!(
            self.engine.post(Event::Observed { record, value }),
            Verdict::Queued
        );
        assert_eq!(self.engine.run(), Verdict::Accepted);
        self.take();
    }

    fn mounted(&mut self, test_id: &str) -> bool {
        matches!(
            self.engine.sync(Question::Find {
                test_id: test_id.into()
            }),
            Ok(Answered::Node(Some(_)))
        )
    }

    /// The host's answer to the published row, as the UIKit consumer sends it.
    fn answer(&mut self, row: ScrollPlacement, applied: f64, offset: f64) {
        self.respond(row, applied, offset, false);
    }

    fn respond(&mut self, row: ScrollPlacement, applied: f64, offset: f64, cancelled: bool) {
        let h = self.snapshot.header;
        let (record, value) = placement_observation(
            h.session,
            h.generation,
            self.target(),
            [row.sequence, row.input_epoch, row.run],
            applied,
            offset,
            cancelled,
        );
        assert_eq!(record.phase, Phase::Completed as u32);
        assert_eq!(
            self.engine.post(Event::Observed { record, value }),
            Verdict::Queued
        );
        assert_eq!(self.engine.run(), Verdict::Accepted);
        self.take();
    }
}

#[test]
fn a_reader_at_the_end_of_a_following_list_receives_its_end_until_answered() {
    let mut lab = Lab::boot("scrollFollowEnd=true");
    assert_eq!(lab.row(), None, "an overflowing first page placed itself");
    lab.drag_to(600., 600.);
    assert_eq!(lab.row(), None, "a reader at the end received a placement");
    lab.press("add");
    let row = lab.row().expect("an append at the end publishes the end");
    assert_eq!((row.kind, row.sequence), (0, 1));
    lab.answer(row, 0., 640.);
    assert_eq!(lab.row(), None, "an answered end stays published");
    assert!(lab.take().is_none(), "a quiet frame published a revision");
    // A drag away breaks the pin: the next append keeps the reader's rows.
    lab.drag_to(300., 640.);
    lab.press("add");
    assert_eq!(
        lab.row(),
        None,
        "an append after a drag away placed the end"
    );
}

#[test]
fn prepends_publish_their_cumulative_displacement_until_answered() {
    let mut lab = Lab::boot("");
    lab.drag_to(400., 600.);
    lab.press("prepend");
    let first = lab
        .row()
        .expect("a prepend above the reader publishes its displacement");
    assert_eq!((first.kind, first.run, first.total), (1, 1, 80.));
    lab.press("prepend");
    let second = lab
        .row()
        .expect("a second prepend publishes the run's total");
    assert_eq!(
        (second.kind, second.run, second.total),
        (1, 1, 160.),
        "the run carries the cumulative displacement"
    );
    assert!(second.sequence > first.sequence);
    // A late answer to the first total retires nothing newer.
    lab.answer(first, 80., 480.);
    assert_eq!(lab.row(), Some(second));
    lab.answer(second, 160., 560.);
    assert_eq!(lab.row(), None);
    lab.scroll(560., 680.);
    assert_eq!(lab.row(), None, "the placement's echo started a placement");
}

#[test]
fn rows_that_move_inside_a_section_leave_the_host_no_vote() {
    let source = |rows: usize| {
        format!(
            r#"component App
  state every = 0
  state first = 0
  action prepend
    every = every + 2
  action prependFirst
    first = first + 2
  view
    column width="100%" height="100%"
      button testId="prepend" press=prepend
        text "Prepend"
      button testId="prepend-first" press=prependFirst
        text "Prepend to the first section"
      list virtualized=true listStyle="plain" testId="list" width="100%" height=200
        for s in range(12) key=s
          section
            for i in range(every + (s == 0 ? first : 0) + {rows}) key=(s == 0 ? i - first : i) - every
              row width="100%" height=40
                text `Row ${{i}}`
"#
        )
    };
    // Two rows of 52 points, with the card's spacing, arrive at the start of a section.
    let mut lab = Lab::from_source(&source(60), Some(0.));
    lab.drag_to(900., 12. * 60. * 52. - 200.);
    lab.press("prepend");
    let row = lab
        .row()
        .expect("the reader's rows moved inside the section");
    assert_eq!((row.kind, row.total), (2, 104.));

    // The reader is in the second section. The wrappers show how far it moved itself.
    let mut lab = Lab::from_source(&source(4), Some(0.));
    let mut offset = 300.;
    lab.drag_to(offset, 12. * 4. * 52. - 200.);
    for (button, kind, total) in [
        ("prepend-first", 1, 104.),
        ("prepend", 2, 208.),
        ("prepend-first", 1, 104.),
    ] {
        lab.press(button);
        let row = lab.row().expect("rows above the reader moved the reader");
        assert_eq!((row.kind, row.total), (kind, total), "{button}");
        offset += f64::from(total);
        lab.answer(row, f64::from(total), offset);
    }
}

#[test]
fn an_answer_from_the_displayed_list_waits_for_the_frame_in_flight() {
    let mut lab = Lab::boot("");
    lab.drag_to(400., 600.);
    lab.press("prepend");
    let shift = lab.row().unwrap();

    lab.run_press("add");
    let next = lab.engine.take_revision().unwrap().unwrap();
    lab.answer(shift, 80., 480.);
    lab.present(&next);
    assert_eq!(lab.row(), Some(shift));

    lab.take().expect("withdraw the answered shift");
    assert_eq!(lab.row(), None);
    assert!(lab.take().is_none());
}

#[test]
fn the_first_and_resized_ports_fill_before_any_scroll_report() {
    let list = source("initial-item-count=1", 200).replace("height=200", "height=\"50%\"");
    let mut lab = Lab::from_source(&list, Some(0.));
    assert!(lab.mounted("item-4"));
    assert!(!lab.mounted("item-14"));

    assert_eq!(
        lab.engine.resize(Viewport {
            width: 320.,
            height: 1200.,
            font: 16.,
        }),
        Verdict::Accepted
    );
    lab.take().unwrap();
    assert!(lab.mounted("item-14"));
    assert!(!lab.mounted("item-199"));
    assert_eq!(lab.row(), None);
    assert!(lab.take().is_none());
}

#[test]
fn a_host_that_does_not_place_lists_receives_no_request() {
    let mut lab = Lab::boot_with("scrollFollowEnd=true", 20, None);
    lab.drag_to(600., 600.);
    lab.press("add");
    assert_eq!(lab.row(), None);
    lab.drag_to(400., 640.);
    lab.press("prepend");
    assert_eq!(lab.row(), None);
}

#[test]
fn opening_at_the_end_requires_a_placement_consumer() {
    use exact_core_plan::AdmissionHost::*;
    let plan = contract::compile(&source(r#"scroll-start="end""#, 20)).unwrap();
    assert!(exact_core_link::admit_ios(&plan, false)
        .unwrap()
        .missing
        .is_empty());
    exact_core_link::emit_appkit(&plan, false, false, true, false).unwrap();
    for host in [Portable, AndroidCanvas, AppKit, AndroidHybrid] {
        let admission = exact_core_link::DYNAMIC
            .admit_on(host, &plan, |_, _| {})
            .unwrap();
        assert_eq!(
            admission.missing.contains_key("list.window-policy"),
            matches!(host, Portable | AndroidCanvas)
        );
    }
}

/// The last movement can be the first to leave a quiet interval.
#[test]
fn a_short_drag_without_live_reports_breaks_the_pin() {
    let mut lab = Lab::long("scrollFollowEnd=true");
    lab.drag_to(7800., 7800.);
    lab.notice(1, 7800.);
    lab.engine.set_scroll_interactive(true);
    lab.scroll(7780., 7800.);
    lab.engine.set_scroll_interactive(false);
    lab.notice(1, 7780.);
    lab.press("add");
    assert_eq!(
        lab.row(),
        None,
        "an append after a short drag placed the end"
    );
}

/// A page with a list is resized before its host has shown it. The list mounts the rows that it does
/// in a page opened at that size, at its start and at the place that the host asks for. A list that
/// was put there before the resize keeps the place as one that was shown there.
#[test]
fn a_resize_before_the_first_frame_keeps_the_place_of_a_list() {
    struct Wraps;
    impl StyledPlatform for Wraps {
        fn measure(&self, r: &exact_scene::text::Measurement<'_>) -> Metrics {
            let chars: usize = r.runs.iter().map(|run| run.text.chars().count()).sum();
            let wide = chars as f32 * 8.;
            let width = match r.width {
                exact_schema::AxisOffer::Definite(width) => width.max(8.),
                exact_schema::AxisOffer::MinContent => 8.,
                exact_schema::AxisOffer::MaxContent => wide,
            };
            Metrics::new(wide.min(width), 16. * (wide / width).ceil().max(1.), 12.)
        }
    }
    #[derive(Clone, Copy, PartialEq)]
    enum Between {
        Nothing,
        Placed(f64),
        Shown(f64),
    }
    type Rows = Vec<(u32, f32, f32, f32)>;
    fn rows(lab: &mut Lab) -> Rows {
        let mut rows = Vec::new();
        for i in 0..200 {
            let id = format!("item-{i}");
            if lab.mounted(&id) {
                let id = lab.find(&id);
                let row = lab.snapshot.parent(id).unwrap();
                let [row, item] = [row, id].map(|id| lab.snapshot.item(id).unwrap().node);
                rows.push((i, row.y, item.width, item.height));
            }
        }
        rows
    }
    let page = source("", 200)
        .replace("height=200", "height=\"50%\"")
        .replace(" height=(i == 180 && count > 200 ? 60 : 40)", "")
        .replace(
            "Row ${i}",
            "Row ${i}, two lines long in a narrow list and one in a wide",
        );
    let plan = contract::compile(&page).unwrap();
    // The rows after the last resize and the `after` calls that prepare the list for it.
    let at = |sizes: &[(f32, f32)], between: Between, after: &[Option<f64>]| {
        let viewport = |(width, height)| Viewport {
            width,
            height,
            font: 16.,
        };
        let host = HostInputs {
            viewport: viewport(sizes[0]),
            platform: Box::new(Wraps),
            column: exact_kernel_style::style::metrics::Column::Ios,
        };
        let mut engine = CoreEngine::new(&plan, 1, host).unwrap();
        engine.set_list_placement(true, 0.);
        engine.open("/").unwrap();
        let mut lab = Lab {
            engine,
            snapshot: Snapshot::default(),
            list: 0,
        };
        let prepare = |lab: &mut Lab, places: &[Option<f64>]| {
            for &place in places {
                lab.engine.prepare_list_viewports_at(|_| place).unwrap();
            }
        };
        for &size in &sizes[1..] {
            if let Between::Placed(place) | Between::Shown(place) = between {
                prepare(&mut lab, &[Some(place); 2]);
            }
            if matches!(between, Between::Shown(_)) {
                lab.take();
            }
            assert_eq!(lab.engine.resize(viewport(size)), Verdict::Accepted);
            if between == Between::Nothing {
                let work = lab.engine.work().unwrap().1;
                assert_eq!(work.solver_questions, 0, "the page has not settled");
            }
        }
        prepare(&mut lab, after);
        lab.take();
        rows(&mut lab)
    };
    let (narrow, wide) = ((320., 400.), (700., 900.));
    for (from, to) in [(narrow, wide), (wide, narrow)] {
        for place in [3000., 1e6] {
            // The first call measures the rows at the start, the next one moves the list.
            for (calls, moved) in [(1, false), (2, true)] {
                let after = vec![Some(place); calls];
                let new = at(&[to], Between::Nothing, &after);
                assert_eq!(new[0].0 > 50, moved, "{place} to {to:?}: {:?}", new[0]);
                for sizes in [vec![from, to], vec![to, from, to]] {
                    let early = at(&sizes, Between::Nothing, &after);
                    assert_eq!(early, new, "{place} {sizes:?}");
                }
            }
            let shown = at(&[from, to], Between::Shown(place), &[None]);
            assert!(shown[0].0 > 50, "{place} to {to:?}: {:?}", shown[0]);
            let placed = at(&[from, to], Between::Placed(place), &[None]);
            assert_eq!(placed, shown, "{place} to {to:?}");
        }
    }
}

/// A reveal supersedes the end that a pinned list would settle on.
#[test]
fn a_reveal_from_the_end_of_a_pinned_list_keeps_its_destination() {
    for (offset, pinned) in [(7400., false), (7800., true)] {
        let mut lab = Lab::long("scrollFollowEnd=true");
        lab.drag_to(offset, 7800.);
        lab.press("jump");
        assert!(
            lab.mounted("item-0"),
            "pinned={pinned}: the revealed row is not mounted"
        );
    }
}

#[cfg(exact_host_appkit)]
#[test]
fn the_initial_top_wins_over_the_end_until_the_reader_returns() {
    let mut lab = Lab::long(r#"scroll-start="end" scrollFollowEnd=true scrollTop=0"#);
    assert!(lab.row().is_none(), "the initial top competed with the end");
    lab.drag_to(7800., 7800.);
    lab.press("add");
    assert_eq!(lab.row().map(|row| row.kind), Some(0));
}

#[cfg(exact_host_appkit)]
#[test]
fn an_authored_jump_supersedes_follow_only_when_the_top_changes() {
    let app = source("scrollFollowEnd=true scrollTop=requested", 200)
        .replace("state before", "state requested = 7800\n  state before")
        .replace(
            "count = count + 1",
            "count = count + 1\n    requested = 400",
        );
    let mut lab = Lab::from_source(&app, Some(0.5));
    assert!(lab.mounted("item-199"), "the first window missed scrollTop");
    lab.drag_to(7800., 7800.);
    lab.press("add");
    assert!(
        lab.row().is_none(),
        "an end competed with the authored jump"
    );
    lab.scroll(400., 7860.);
    lab.press("add");
    assert!(lab.row().is_none(), "the jump left the reader pinned");
    lab.drag_to(7900., 7900.);
    lab.press("add");
    assert_eq!(lab.row().map(|row| row.kind), Some(0));
}

#[cfg(exact_host_appkit)]
#[test]
fn a_reveal_to_the_last_row_resumes_following_at_the_reported_end() {
    let app = source("scrollFollowEnd=true", 200).replace(
        r#"scrollIntoView("feed", 0, block="start")"#,
        r#"scrollIntoView("feed", 199, block="end")"#,
    );
    let mut lab = Lab::from_source(&app, Some(0.5));
    lab.press("jump");
    assert_ne!(lab.find("item-199"), 0);
    lab.scroll(7800., 7800.);
    lab.press("add");
    assert_eq!(lab.row().map(|row| row.kind), Some(0));
}

#[cfg(exact_host_appkit)]
#[test]
fn an_element_reveal_supersedes_a_deferred_end_even_when_already_visible() {
    use exact_core_engine::{HostCommand, RevealPosition};

    for (block, offset) in [("end", 480.), ("nearest", 600.)] {
        let app = source("scrollFollowEnd=true", 20)
            .replace("row testId=", "row id=`target${i}` testId=")
            .replace(
                r#"scrollIntoView("feed", 0, block="start")"#,
                &format!(r#"scrollIntoView("target16", block="{block}", behavior="instant")"#),
            );
        let mut lab = Lab::from_source(&app, Some(0.5));
        lab.drag_to(600., 600.);
        lab.notice(1, 600.);
        lab.press("add");
        assert_eq!(lab.row(), None);
        // Layout reports the larger range while the finger stays still.
        lab.scroll(600., 640.);
        assert_eq!(lab.row(), None);
        lab.press("jump");
        let end = lab.row().unwrap();
        assert_eq!((end.kind, end.input_epoch), (0, 1));
        let target = lab.find("item-16");
        assert!(lab.commands().iter().any(|command| {
            matches!(command, HostCommand::Reveal(id, RevealPosition::Align { .. }) if *id == target)
        }));
        // AppKit consumes the superseded row at the clip's actual position.
        lab.respond(end, 0., offset, true);
        lab.notice(1, offset);
        if offset != 600. {
            lab.scroll(offset, 640.);
        }
        lab.press("add");
        assert_ne!(lab.row().map(|row| row.kind), Some(0), "{block}");
        lab.press("prepend");
        assert_eq!(lab.row().map(|row| (row.kind, row.total)), Some((1, 80.)));
    }
}

#[cfg(exact_host_appkit)]
#[test]
fn an_append_cannot_follow_the_end_over_a_reveal_before_the_range_report() {
    use exact_core_engine::{HostCommand, RevealPosition};
    let app = source("scrollFollowEnd=true", 20)
        .replace("row testId=", "row id=`target${i}` testId=")
        .replace(
            r#"scrollIntoView("feed", 0, block="start")"#,
            "count = count + 1\n    scrollIntoView(\"target16\", block=\"nearest\", behavior=\"instant\")",
        );
    for (separate, report_range) in [(true, false), (true, true), (false, false), (false, true)] {
        let app = if separate {
            app.replace("count = count + 1\n    scrollIntoView", "scrollIntoView")
        } else {
            app.clone()
        };
        let mut lab = Lab::from_source(&app, Some(0.5));
        lab.drag_to(600., 600.);
        lab.notice(1, 600.);
        if separate {
            lab.press("add");
            assert_eq!(lab.row(), None);
        }
        lab.press("jump");
        let target = lab.find("item-16");
        assert!(lab.commands().iter().any(|command| {
            matches!(command, HostCommand::Reveal(id, RevealPosition::Align { .. }) if *id == target)
        }));
        // The target is visible. AppKit cancels any deferred End without moving the clip.
        let end = lab.row().expect("the reveal must carry the measured end");
        assert_eq!((end.kind, end.input_epoch), (0, 1));
        lab.respond(end, 0., 600., true);
        if report_range {
            lab.scroll(600., 640.);
        }
        lab.notice(1, 600.);
        assert_eq!(lab.row(), None, "rest followed the append over the reveal");
        lab.press("add");
        assert_eq!(lab.row(), None);
        lab.press("prepend");
        assert_eq!(lab.row().map(|row| (row.kind, row.total)), Some((1, 80.)));
    }
}

/// A list that opens at its start corrects a prepend before its end is measured.
#[test]
fn a_long_list_that_opens_at_its_start_corrects_a_prepend() {
    let mut lab = Lab::long("scrollFollowEnd=true");
    lab.drag_to(400., 7800.);
    lab.press("prepend");
    assert_eq!(lab.row().map(|r| (r.kind, r.total)), Some((1, 80.)));
}

/// A mounted row above the reader that measures taller moves the reader's row:
/// its growth is published as a displacement.
#[test]
fn a_measured_row_above_the_reader_publishes_its_growth() {
    let mut lab = Lab::long("scrollFollowEnd=true");
    lab.drag_to(7800., 7800.);
    lab.drag_to(7300., 7800.);
    assert!(lab.mounted("item-180"));
    lab.press("add");
    lab.scroll(7300., 7840.);
    assert_eq!(lab.row().map(|r| (r.kind, r.total)), Some((1, 20.)));
}

/// A host's vote sees only the rows that one scene moves. A picture in the visible
/// row 12 leaves the rows above it in place, and a followed end stays the end.
#[test]
fn a_picture_that_loads_above_the_reader_moves_the_list_in_the_same_scene() {
    let feed = |follow| {
        format!(
            r#"component App
  view
    list virtualized=true listStyle="none" estimated-item-height=40 testId="list" width="100%" height=200 scrollFollowEnd={follow}
      for i in range(200) key=i
        row width="100%" min-height=40
          if i == 8 || i == 12 || i == 194
            image "https://door.example/first.png" testId=`picture-${{i}}`
"#
        )
    };
    for (at, row, live, placement) in [
        (400., 8, false, Some((1, 60.))),
        (400., 8, true, Some((1, 60.))),
        (400., 12, false, None),
        (7800., 194, false, Some((0, 0.))),
    ] {
        let mut lab = Lab::from_source(&feed(at == 7800.), Some(0.));
        lab.drag_to(at, 7800.);
        if live {
            lab.engine.set_scroll_interactive(true);
            lab.scroll(at, 7800.);
        }
        let node = lab.find(&format!("picture-{row}"));
        let size = exact_image_api::ImageSize {
            session: lab.snapshot.header.session,
            revision: lab.snapshot.header.revision,
            node,
            generation: lab.snapshot.item(node).unwrap().node.generation,
            source: "https://door.example/first.png".into(),
            width: 60.,
            height: 100.,
        };
        assert_eq!(lab.engine.image_sizes(&[size]), Verdict::Accepted);
        lab.take();
        let placed = lab.row().map(|r| (r.kind, r.total));
        assert_eq!(placed, placement, "row {row} at {at}, live {live}");
        if placement.is_none() {
            lab.scroll(at, 7860.);
            assert!(lab.row().is_none(), "the report moved the list");
        }
    }
}

#[test]
fn a_large_prepend_keeps_the_live_and_deferred_windows_without_filling_the_gap() {
    let mut lab = Lab::long("");
    lab.engine.set_scroll_interactive(true);
    lab.scroll(400., 7800.);
    lab.press("page");
    let row = lab.row().unwrap();
    assert_eq!(row.total, 3040.);
    assert!(lab.mounted("item-10"), "the edit left a blank viewport");
    assert!(lab.mounted("item-16"), "no buffer for the next drag step");
    lab.scroll(480., 10840.);
    assert!(lab.mounted("item-12"), "a short drag exposed a spacer");
    assert!(lab.mounted("item-88"), "the pending destination vanished");
    assert!(!lab.mounted("item-50"), "mounted the intervening page");
    lab.engine.set_scroll_interactive(false);
    lab.scroll(480., 10840.);
    assert_eq!(lab.row(), Some(row));
    lab.answer(row, 3040., 3520.);
    lab.scroll(3520., 10840.);
    assert_eq!(lab.row(), None);
    assert!(lab.mounted("item-88"));
    assert!(!lab.mounted("item-12"));

    lab.engine.set_scroll_interactive(true);
    lab.scroll(3520., 10840.);
    lab.press("page");
    let removal = lab.row().unwrap();
    assert_eq!(removal.total, -3040.);
    assert!(lab.mounted("item-88"));
    assert!(lab.mounted("item-86"), "no buffer for a reverse step");
    lab.scroll(3440., 7800.);
    assert!(lab.mounted("item-86"));
    assert!(lab.mounted("item-10"));
    assert!(!lab.mounted("item-50"));
    lab.engine.set_scroll_interactive(false);
    lab.scroll(3440., 7800.);
    lab.answer(removal, -3040., 400.);
    lab.scroll(400., 7800.);
    assert_eq!(lab.row(), None);
    assert!(lab.mounted("item-10"));
    assert!(!lab.mounted("item-86"));
}

#[test]
fn a_reversal_counts_from_the_edit_even_when_publication_is_late() {
    let mut lab = Lab::long("");
    lab.engine.set_scroll_interactive(true);
    lab.scroll(1800., 7800.);
    lab.run_press("page");
    lab.scroll(1950., 7800.);
    let row = lab.row().unwrap();
    assert_eq!(row.total, 3040.);
    lab.scroll(1700., 10840.);
    lab.engine.set_scroll_interactive(false);
    lab.scroll(1700., 10840.);
    assert_eq!(lab.row(), Some(row));
    lab.answer(row, 3040., 4740.);
    assert_eq!(lab.row(), None);
    assert!(lab.mounted("item-118"));
}

#[test]
fn a_displacement_survives_more_than_a_viewport_of_travel() {
    let narrow = source("", 200).replace("height=200 ", "height=100 ");
    for step in [90., 100., 110., -90., -100., -110.] {
        let mut lab = Lab::from_source(&narrow, Some(0.));
        lab.notice(1, 300.);
        lab.engine.set_scroll_interactive(true);
        lab.scroll(300., 7900.);
        lab.press("prepend");
        let row = lab.row().unwrap();
        lab.scroll(300. + step, 7980.);
        lab.engine.set_scroll_interactive(false);
        lab.notice(1, 300. + step);
        assert_eq!(lab.row(), Some(row), "step {step}");
    }
}

/// One physical pixel of the end restores the pin at the host's scale: half a
/// point on a 2x display, the default when the host does not say.
#[test]
fn one_physical_pixel_of_the_end_restores_the_pin_at_the_hosts_scale() {
    for (pixel, pins) in [(0., true), (0.5, true), (1. / 3., false)] {
        let mut lab = Lab::boot_with("scrollFollowEnd=true", 200, Some(pixel));
        lab.drag_to(7799.5, 7800.);
        lab.press("add");
        assert_eq!(lab.row().map(|r| r.kind) == Some(0), pins, "pixel {pixel}");
    }
}

/// The rest notice can reach core before the gesture's settled report, which
/// is still the reader's.
#[test]
fn a_rest_notice_before_the_settled_report_still_breaks_the_pin() {
    let mut lab = Lab::long("scrollFollowEnd=true");
    lab.drag_to(7800., 7800.);
    lab.notice(1, 7800.);
    lab.notice(1, 7800.);
    lab.engine.set_scroll_interactive(true);
    lab.scroll(7780., 7800.);
    lab.engine.set_scroll_interactive(false);
    lab.press("add");
    assert_eq!(lab.row(), None, "an append after the drag placed the end");
}

#[test]
fn a_reordered_row_does_not_take_the_reader_along() {
    for (keys, shift) in [
        ("i == 10 ? 110 : i == 110 ? 10 : i", 0.),
        ("i == 10 ? 110 : i > 10 && i <= 110 ? i - 1 : i", 40.),
        ("i >= 10 && i < 15 ? 24 - i : i", 160.),
        ("i >= 10 && i < 15 ? 200 + i : i", 0.),
    ] {
        let app = source("", 200)
            .replace("before = before + 2", "before = 1")
            .replace(
                "range(before + count) key=i - before",
                &format!("range(count) key=(before == 0 ? i : ({keys}))"),
            );
        let mut lab = Lab::from_source(&app, Some(0.5));
        lab.drag_to(400., 7800.);
        lab.press("prepend");
        assert_eq!(lab.row().map_or(0., |row| row.total), shift, "{keys}");
    }
}

#[test]
fn a_prepend_that_remeasures_the_rows_below_keeps_the_top_row() {
    let app = source("", 200)
        .replace("i == 180 && count > 200", "i >= 12")
        .replace("height=200", "height=240");
    let mut lab = Lab::from_source(&app, Some(0.5));
    lab.drag_to(400., 7800.);
    lab.press("prepend");
    assert_eq!(lab.row().map(|row| row.total), Some(80.));
}

#[test]
fn a_row_that_grows_near_the_top_of_the_list_stays_there() {
    // Rows 10 to 14 are in view, and most of them move when row 11 grows.
    let app = source("", 200).replace(
        "i == 180 && count > 200 ? 60",
        "i == 11 && count > 200 ? 100",
    );
    let mut lab = Lab::from_source(&app, Some(0.5));
    lab.drag_to(400., 7800.);
    lab.press("add");
    assert_eq!(lab.row().map_or(0., |row| row.total), 0.);
}

#[test]
fn a_drop_with_a_resize_holds_the_offset_through_measurement() {
    let mut lab = Lab::from_source(
        r#"component App:
  state items = ["a","b","c","d","e","f","g","h","i","j"]
  state port = 200
  action drop(item: string, before: option<string>):
    items = ["a","b","d","e","f","c","g","h","i","j"]
    port = 190
  view:
    list id="list" testId="list" listStyle="none" width="100%" virtualized=true reorderdrop=drop estimated-item-height=40 height=port:
      for row in items key=row:
        box reorderFor="list" width=40 height=40
"#,
        Some(0.5),
    );
    lab.drag_to(80., 200.);
    assert_eq!(
        lab.engine.post(Event::Native {
            target: lab.target(),
            kind: exact_scene::NativeEvent::ReorderDrop,
            request: 0,
            value: r#"["c","g","list","list"]"#.into(),
        }),
        Verdict::Queued
    );
    assert_eq!(lab.engine.run(), Verdict::Accepted);
    lab.take().unwrap();
    assert_eq!(lab.snapshot.item(lab.list).unwrap().node.height, 190.);
    assert_eq!(lab.row(), None);
}

/// A reader who drags from an end the host applied without an echo leaves it.
#[test]
fn a_drag_from_an_unechoed_end_breaks_the_pin() {
    let mut lab = Lab::long("scrollFollowEnd=true");
    lab.drag_to(7800., 7800.);
    lab.press("add");
    let end = lab.row().expect("an append at the end publishes the end");
    lab.answer(end, 0., 7840.);
    lab.drag_to(7820., 7840.);
    lab.press("add");
    assert_eq!(lab.row(), None, "an append after the drag placed the end");
}

/// Half-point steps on a 2x display leave the end once past a pixel.
#[test]
fn half_point_steps_at_2x_break_the_pin() {
    let mut lab = Lab::boot_with("scrollFollowEnd=true", 200, Some(0.5));
    lab.drag_to(7800., 7800.);
    lab.engine.set_scroll_interactive(true);
    for offset in [7799.5, 7799., 7798.5, 7798.] {
        lab.scroll(offset, 7800.);
    }
    lab.engine.set_scroll_interactive(false);
    lab.scroll(7798., 7800.);
    lab.press("add");
    assert_eq!(lab.row(), None, "an append after the steps placed the end");
}

/// A third of a point from the end is one physical pixel at 3x.
#[test]
fn a_third_of_a_point_at_3x_restores_the_pin() {
    let mut lab = Lab::boot_with("scrollFollowEnd=true", 20, Some(1. / 3.));
    lab.drag_to(400., 600.);
    lab.drag_to(600. - 1. / 3., 600.);
    lab.press("add");
    assert_eq!(lab.row().map(|r| r.kind), Some(0));
}

/// A stale answer leaves the echo of the newer one recognised.
#[test]
fn a_stale_answer_does_not_replace_the_echo_of_a_newer_one() {
    let mut lab = Lab::boot("scrollFollowEnd=true");
    lab.drag_to(600., 600.);
    lab.press("add");
    let first = lab.row().expect("an append at the end publishes the end");
    lab.press("add");
    let second = lab.row().expect("a second append publishes the end again");
    assert!(second.sequence > first.sequence);
    lab.answer(second, 0., 680.);
    lab.answer(first, 0., 640.);
    assert_eq!(lab.row(), None);
    lab.scroll(680., 680.);
    assert_eq!(
        lab.row(),
        None,
        "the echo of the newer answer placed the end"
    );
}

/// An unechoed answer at 7840 is the reader's baseline: a drag back to 7800
/// leaves the end, and a finger held at 7840 while rows grow keeps it.
#[test]
fn an_unechoed_answer_moves_the_readers_baseline() {
    let mut lab = Lab::long("scrollFollowEnd=true");
    lab.drag_to(7800., 7800.);
    lab.press("add");
    let end = lab.row().expect("an append at the end publishes the end");
    lab.answer(end, 0., 7840.);
    lab.drag_to(7800., 7840.);
    lab.press("add");
    assert_eq!(
        lab.row(),
        None,
        "an append after the drag back placed the end"
    );

    let mut lab = Lab::long("scrollFollowEnd=true");
    lab.drag_to(7800., 7800.);
    lab.press("add");
    let end = lab.row().expect("an append at the end publishes the end");
    lab.answer(end, 0., 7840.);
    lab.engine.set_scroll_interactive(true);
    lab.press("add");
    lab.scroll(7840., 7880.);
    lab.engine.set_scroll_interactive(false);
    lab.scroll(7840., 7880.);
    assert_eq!(
        lab.row().map(|r| r.kind),
        Some(0),
        "a finger held at the end did not follow at rest"
    );
}

// A nearest reveal of a visible element leaves UIKit's offset unchanged.
#[cfg(target_os = "ios")]
#[test]
fn an_element_reveal_during_a_drag_supersedes_only_its_lists_end() {
    use exact_core_engine::{HostCommand, RevealPosition};

    for (separate, outside, report_range) in [
        (true, true, false),
        (false, false, false),
        (true, false, false),
        (false, false, true),
        (true, false, true),
    ] {
        let target = if outside { "outside" } else { "target16" };
        let append = if separate {
            ""
        } else {
            "count = count + 1\n    "
        };
        let app = source("scrollFollowEnd=true", 20)
            .replace("row testId=", "row id=`target${i}` testId=")
            .replace(
                "button testId=\"add\"",
                "button id=\"outside\" testId=\"add\"",
            )
            .replace(
                r#"scrollIntoView("feed", 0, block="start")"#,
                &format!(
                    r#"{append}scrollIntoView("{target}", block="nearest", behavior="instant")"#
                ),
            );
        let mut lab = Lab::from_source(&app, Some(0.5));
        lab.drag_to(600., 600.);
        lab.notice(1, 600.);
        if separate {
            lab.press("add");
        }
        lab.press("jump");
        let commands = lab.commands();
        let target = lab.find(if outside { "add" } else { "item-16" });
        assert!(
            matches!(commands.as_slice(), [HostCommand::Reveal(id, RevealPosition::Align { block: 3, .. })] if *id == target)
        );
        if report_range {
            lab.scroll(600., 640.);
        }
        lab.notice(1, 600.);
        assert_eq!(
            lab.row().map(|r| r.kind),
            outside.then_some(0),
            "separate={separate}, outside={outside}, report_range={report_range}"
        );
        if !outside {
            lab.press("add");
            assert_eq!(lab.row(), None);
            lab.press("prepend");
            assert_eq!(lab.row().map(|r| (r.kind, r.total)), Some((1, 80.)));
        }
    }
}

// UIKit reads the current snapshot again at rest, before taking another frame.
#[cfg(target_os = "ios")]
#[test]
fn an_element_reveal_retires_a_deferred_prepend_before_rest() {
    for separate in [false, true] {
        let prepend = if separate {
            ""
        } else {
            "before = before + 2\n    "
        };
        let app = source("", 20)
            .replace("row testId=", "row id=`target${i}` testId=")
            .replace(
                r#"scrollIntoView("feed", 0, block="start")"#,
                &format!(
                    r#"{prepend}scrollIntoView("target12", block="nearest", behavior="instant")"#
                ),
            );
        let mut lab = Lab::from_source(&app, Some(0.5));
        lab.drag_to(400., 600.);
        lab.notice(1, 400.);
        if separate {
            lab.press("prepend");
            assert_eq!(lab.row().map(|r| (r.kind, r.total)), Some((1, 80.)));
        }
        lab.press("jump");
        assert_eq!(
            lab.row(),
            None,
            "published an obsolete shift, separate={separate}"
        );
        // A new drag can interrupt deceleration before the first rest notice.
        lab.notice(2, 400.);
        lab.notice(1, 480.);
        lab.notice(2, 400.);
        assert_eq!(lab.row(), None);
        lab.press("prepend");
        assert_eq!(lab.row().map(|r| (r.kind, r.total)), Some((1, 80.)));
    }
}

// A later prepend has already advanced core's reading row. UIKit still
// reports its old offset when the finger lifts, before applying the shift.
#[cfg(target_os = "ios")]
#[test]
fn rest_after_a_reveal_keeps_a_new_unapplied_prepend_in_the_window() {
    let app = source("", 200)
        .replace("row testId=", "row id=`target${i}` testId=")
        .replace("before = before + 2", "before = before + 60")
        .replace(
            r#"scrollIntoView("feed", 0, block="start")"#,
            r#"scrollIntoView("target102", block="nearest", behavior="instant")"#,
        );
    let mut lab = Lab::from_source(&app, Some(0.5));
    lab.drag_to(4000., 7800.);
    lab.notice(1, 4000.);
    lab.press("jump");
    assert_eq!(lab.commands().len(), 1);
    lab.press("prepend");
    let shift = lab.row().expect("the later prepend keeps its correction");
    assert_eq!((shift.kind, shift.total), (1, 2400.));
    lab.notice(1, 4000.);
    assert_eq!(lab.row(), Some(shift));
    assert!(lab.mounted("item-162"), "lost the shifted reading row");
    assert!(!lab.mounted("item-102"), "prepared the old offset");
    lab.answer(shift, 2400., 6400.);
    assert_eq!(lab.row(), None);
}

/// An empty chat that follows its end reports no position. Its first page that
/// overflows the port still opens at the end.
#[test]
fn an_empty_following_list_opens_its_first_overflow_at_the_end() {
    let mut lab = Lab::boot_with("scrollFollowEnd=true", 0, Some(0.));
    lab.press("add");
    let row = lab.row().expect("the first page publishes the end");
    assert_eq!(row.kind, 0);
    lab.answer(row, 0., 0.);
    for _ in 0..5 {
        lab.press("add");
    }
    let row = lab.row().expect("the first overflow publishes the end");
    assert_eq!(row.kind, 0);
    lab.answer(row, 0., 40.);
    assert_eq!(lab.row(), None);
    // A list that does not follow keeps its first page where it opened.
    let mut ordinary = Lab::boot_with("", 0, Some(0.));
    for _ in 0..6 {
        ordinary.press("add");
    }
    assert_eq!(ordinary.row(), None);
}

#[cfg(exact_host_appkit)]
#[test]
fn writing_the_current_end_does_not_release_following() {
    let app = source("scrollFollowEnd=true scrollTop=requested", 40)
        .replace("state before", "state requested = 1401\n  state before")
        .replace(
            "scrollIntoView(\"feed\", 0, block=\"start\")",
            "requested = requested == 1400 ? 1401 : 1400",
        );
    // AppKit can round the end by one physical pixel.
    for offset in [1400., 1399.5] {
        let mut lab = Lab::from_source(&app, Some(0.5));
        lab.drag_to(offset, 1400.);
        // AppKit clamps both writes to the same offset, so neither sends a report.
        for _ in 0..2 {
            lab.press("jump");
            assert_eq!(lab.row(), None);
        }
        lab.press("add");
        assert_eq!(lab.row().map(|row| row.kind), Some(0));
        assert!(lab.mounted("item-40"));
    }
}

/// A reveal that ends where the list stands moves nothing, so UIKit and Android send no report.
#[cfg(not(exact_host_appkit))]
#[test]
fn a_list_follows_its_end_after_a_reveal_without_a_report() {
    let mut wrong = Vec::new();
    for (target, follows) in [
        (r#""feed", 199, block="end""#, true),
        (r#""feed", 199, block="end", behavior="smooth""#, true),
        (r#""feed", 150, block="end""#, false),
    ] {
        let app =
            source("scrollFollowEnd=true", 200).replace(r#""feed", 0, block="start""#, target);
        let mut lab = Lab::from_source(&app, Some(0.));
        lab.drag_to(7800., 7800.);
        lab.press("jump");
        lab.press("add");
        if lab.row().is_some_and(|row| row.kind == 0) != follows {
            wrong.push(target);
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[cfg(all(target_os = "macos", not(exact_android_canvas)))]
mod shown;

#[cfg(exact_host_appkit)]
mod reveals;

mod covered;

const SNAP: &str = r#"component App:
  state count = 200
  action add:
    count = count + 1
  view:
    column width=320 height=400:
      button "Add" press=add testId="add"
      list virtualized=true estimated-item-height=100 listStyle="none" testId="list" width=320 height=200 scroll-snap-type="y mandatory":
        for i in range(count) key=i:
          row height=100 scroll-snap-align="start":
            text `Row ${i}`
"#;

fn runs(lab: &Lab) -> &str {
    &lab.snapshot
        .row::<exact_scene::SnapPort>(lab.list)
        .unwrap()
        .1
}

#[test]
fn virtual_snap() {
    let src = SNAP;
    let eager_src = src.replace("virtualized=true estimated-item-height=100", "");
    let eager = Lab::from_source(&eager_src, Some(0.));
    let eager_rows = eager.snapshot.rows::<exact_scene::SnapArea>();
    assert_eq!(eager_rows.len(), 200);
    assert!(runs(&eager).is_empty());
    let mut lab = Lab::from_source(src, Some(0.));
    let mounted = lab.snapshot.rows::<exact_scene::SnapArea>();
    assert!(mounted.len() < eager_rows.len());
    assert!(!mounted.values().any(|(area, _)| area.y == 17200.));
    assert!(eager_rows.values().any(|(area, _)| area.y == 17200.));
    assert_eq!(runs(&lab), "1 0 0 0 200 100");
    lab.engine.set_scroll_interactive(true);
    lab.scroll(17200., 19800.);
    lab.press("add");
    assert_eq!(runs(&lab), "1 0 0 0 201 100");
    let mixed = src.replace(
        "row height=100",
        "row height=(i == 1 || i == 172 ? 120 : 100)",
    );
    let mut lab = Lab::from_source(&mixed, Some(0.));
    assert_eq!(runs(&lab), "1 0 0 0 1 100 1 120 198 100");
    lab.engine.set_scroll_interactive(true);
    lab.scroll(17200., 19820.);
    assert_eq!(runs(&lab), "1 0 0 0 1 100 1 120 170 100 1 120 27 100");
}

#[test]
fn virtual_snap_border() {
    let source = SNAP.replace(
        "height=200",
        r#"height=200 border-top-width=10 border-top-style="solid" border-top-color="red""#,
    );
    let lab = Lab::from_source(&source, Some(0.));
    let first = lab
        .snapshot
        .rows::<exact_scene::SnapArea>()
        .values()
        .map(|(row, _)| row.y)
        .reduce(f32::min)
        .unwrap();
    assert_eq!(first, 10.);
    assert_eq!(runs(&lab), "1 0 10 0 200 100");
}

#[test]
fn virtual_snap_inner_area() {
    let source = SNAP.replace(
        "text `Row",
        "column scroll-snap-align=\"end\":\n              text `Row",
    );
    let lab = Lab::from_source(&source, Some(0.));
    assert!(lab
        .snapshot
        .rows::<exact_scene::SnapArea>()
        .values()
        .any(|(row, _)| row.y_align == 2));
    assert!(runs(&lab).is_empty());
}

#[test]
fn virtual_snap_style() {
    let source = SNAP
        .replace("count = count + 1", "change = !change")
        .replace("state count", "state change = false\n  state count")
        .replace(
            r#"scroll-snap-align="start""#,
            r#"scroll-snap-align=(change && i == 1 ? "end" : "start")"#,
        );
    let mut lab = Lab::from_source(&source, Some(0.));
    assert_eq!(runs(&lab), "1 0 0 0 200 100");
    lab.press("add");
    assert!(runs(&lab).is_empty());
    lab.press("add");
    assert_eq!(runs(&lab), "1 0 0 0 200 100");
}

#[test]
fn virtual_snap_in_flight() {
    let source = SNAP.replace("row height=100", "row height=(i == 100 ? 120 : 100)");
    let mut lab = Lab::from_source(&source, Some(0.));
    assert_eq!(runs(&lab), "1 0 0 0 200 100");
    lab.notice(1, 0.);
    lab.engine.set_scroll_interactive(true);
    lab.scroll(9900., 19800.);
    assert!(lab.row().is_none(), "the visible rows did not move");
    assert_eq!(runs(&lab), "1 0 0 0 100 100 1 120 99 100");
    lab.scroll(17220., 19820.);
    assert!(lab
        .snapshot
        .rows::<exact_scene::SnapArea>()
        .values()
        .any(|(row, _)| row.y == 17220.));
}

#[test]
fn a_jump_keeps_the_native_clip_through_measurement() {
    for (height, at, limit, end) in [
        ("40", 2990., 3000., 3000.),
        ("i == 73 ? 20 : 40", 2990., 3000., 2980.),
        ("i == 73 ? 20 : i == 78 ? 60 : 40", 2990., 3000., 3000.),
        ("i == 73 ? 60 : 40", 3020., 3084., 3020.),
    ] {
        let src = source("", 80).replace("i == 180 && count > 200 ? 60 : 40", height);
        let mut lab = Lab::from_source(&src, Some(0.5));
        lab.scroll(0., limit);
        lab.scroll(at, limit);
        let revision = lab.snapshot.header.revision;
        let first = lab.engine.probe_window_position(lab.list).unwrap();
        assert_eq!(
            (first.offset, first.maximum),
            (at.min(end), end),
            "{height}"
        );
        assert_eq!(lab.row(), None, "{height}");
        lab.scroll(at, limit);
        assert_eq!(lab.snapshot.header.revision, revision, "{height}");
        assert_eq!(lab.engine.probe_window_position(lab.list), Some(first));
    }
}
