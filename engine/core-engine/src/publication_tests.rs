use super::Staged;

impl Staged {
    /// Seed: leave out the last changed side row, from the revision and the projection.
    pub(crate) fn drop_last_row(&mut self) {
        struct Last<'a>(&'a mut exact_scene::Sides, bool);
        impl exact_scene::Visit for Last<'_> {
            fn side<R: exact_scene::Side>(&mut self) {
                if !self.1 {
                    self.1 = R::of_mut(self.0).pop_last().is_some();
                }
            }
        }
        exact_scene::each_side(&mut Last(&mut self.rows, false));
    }
}

#[cfg(all(exact_native, not(any(exact_host_appkit, target_os = "linux"))))]
#[test]
fn plain_sites_fit_the_authored_vector() {
    use core::mem::{size_of, size_of_val};

    let plan = contract::compile("component App\n  view\n    text \"Hello\"\n").unwrap();
    let engine = crate::failure_tests::grid_engine(&plan, 1, 420.);
    let sites = &engine.view.sites;
    let bytes = size_of_val(&sites.authored) + size_of_val(&sites.repeated);
    assert_eq!(bytes, size_of::<Vec<(super::Kind, super::Site)>>());
    assert!(sites.repeated.is_none());
}

#[test]
fn the_fixed_label_publishes_the_font_measured_after_each_resize() {
    use crate::failure_tests::{Host, Op};
    use exact_engine_api::{Engine, Verdict, Viewport};
    let plan = contract::compile("component App:\n  view:\n    text \"A single label\"\n").unwrap();
    let mut host = Host::new(&plan);
    host.engine.open("/").unwrap();
    for font in [16., 22., 14.] {
        if font != 16. {
            let viewport = Viewport {
                width: 320.,
                height: 640.,
                font,
            };
            assert_eq!(host.engine.resize(viewport), Verdict::Accepted);
        }
        host.apply(&Op::Present);
        let reader = host.engine.session.as_ref().unwrap().reader();
        let row = reader.get(exact_core::SlotId::initial(0)).unwrap();
        let text = row.text.try_string().unwrap();
        let label = super::HostRow::update(1, row, vec![]).unwrap();
        let mut sides = exact_scene::Sides::default();
        super::helpers::fixed_label(&label, &mut sides, text);
        assert_eq!(sides.fonts[&1].0, exact_scene::Font::new(1, font));
        assert_eq!(sides.texts[&1].1, "A single label");
    }
}

#[cfg(all(exact_native, exact_positions))]
#[test]
fn a_column_retired_at_its_published_offsets_leaves_nothing_pending() {
    use exact_engine_api::*;

    let plan = contract::compile(
        r#"component App:
  state t = 0
  state n = 3
  action move:
    t = 1
  action add:
    t = 0
    n = 4
  action drop:
    n = 3
  view:
    column:
      button press=move testId="move":
        text "Move"
      button press=add testId="add":
        text "Add"
      button press=drop testId="drop":
        text "Drop"
      for i in range(n) key=i:
        box height=5 background-color="blue" translate=`${t}px ${i}px`
"#,
    )
    .unwrap();
    let mut engine = crate::failure_tests::grid_engine(&plan, 1, 480.);
    engine.open("/").unwrap();
    let shown = engine.take_revision().unwrap().unwrap().header;
    let shown = Acknowledgement::new(shown.session, shown.revision, shown.generation);
    assert_eq!(engine.acknowledge(shown), Verdict::Accepted);
    for id in ["move", "add", "drop"] {
        let question = Question::Find { test_id: id.into() };
        let Ok(Answered::Node(Some(node))) = engine.sync(question) else {
            panic!("{id}");
        };
        assert_eq!(engine.post(Event::Press { node }), Verdict::Queued);
        assert_eq!(engine.run(), Verdict::Accepted);
    }
    assert!(engine.take_revision().unwrap().is_none());
    assert!(!engine.session.as_ref().unwrap().core().has_revision());
}

/// A batch of caption edits must match a whole walk without scanning the batch per parent.
#[cfg(all(exact_native, debug_assertions))]
#[test]
fn changed_rows_find_their_buttons_without_reading_every_changed_row() {
    use crate::failure_tests::Op;
    use crate::kept_tests::{booted, present_one};
    // A caption changes alone, aligns its button, or changes beside its button's label.
    let mut source = String::from(
        r#"component App
  state n = 0
  action turn
    n = 1 - n
  view
    column
      button "Turn" press=turn testId="turn"
      for i in range(512) key=i
        button press=turn
          text `${n}`
        button press=turn
          text "Align" text-align=(n == 0 ? "left" : "right")
        button press=turn aria-label=`Row ${n}`
          text `${n}`
          image "symbol:close"
"#,
    );
    // Each group changes three captions and two buttons. Tier 2 adds two runs
    // and their two shared text ancestors, each projected once.
    let (projected, limit) = if cfg!(exact_tier2_text) {
        source.push_str(
            r#"        text
          text
            text `${n}`
            text `${n}`
"#,
        );
        (9, 160)
    } else {
        (5, 96)
    };
    let plan = contract::compile(&source).unwrap();
    let (mut host, mut whole) = (booted(&plan), booted(&plan));
    whole.engine.tests.seed = crate::Seed::FullProjection;
    for _ in 0..2 {
        let before = host.engine.table_work().unwrap();
        let [shown, walked] = [&mut host, &mut whole].map(|host| {
            assert_eq!(host.apply(&Op::Press("turn")), "(Queued, Accepted)");
            present_one(host)
        });
        assert!(shown == walked, "the revision differs from the whole walk");
        let after = host.engine.table_work().unwrap();
        assert_eq!(
            after.sites_projected - before.sites_projected,
            projected * 512
        );
        let compared = after.entries_compared - before.entries_compared;
        assert!(compared <= limit * 512, "{compared} rows compared");
    }
}

/// Rows that only move publish what a whole walk does, among rows that also scale, stack, change
/// colour, come and go, and rows whose move ends where it began.
#[cfg(exact_native)]
#[test]
fn moved_rows_match_a_whole_walk() {
    use crate::failure_tests::Op;
    use crate::kept_tests::{booted, present_next};
    const ROWS: u64 = 24;
    let plan = contract::compile(
        r##"type Row = { id: number, x: number, y: number, look: number }

component App:
  state rows: Row[64] = []
  state tick = 0
  action step:
    let turn = tick + 1
    tick = turn
    rows = range(24).filter(i => turn % 3 != 0 || (turn * 7 + i * 5) % 11 != 0).map(i => Row(id=i, x=(turn * (i % 5) * 13) % 40 / 8, y=i % 4 == 0 ? 0 : (turn * i) % 9 - 4, look=i % 6 == 0 ? turn % 4 : i % 6))
  action rest:
    tick = tick
  view:
    column:
      button press=step testId="step":
        text "Step"
      button press=rest testId="rest":
        text "Rest"
      view position="relative" width=100 height=(tick % 5 == 0 ? 90 : 100):
        for r in rows key=r.id:
          view position="absolute" left=0 top=0 width=10 height=10 background-color=(r.look == 1 ? "red" : "blue") translate=`${r.x}px ${r.y}px` scale=(r.look == 2 ? 2 : 1) opacity=(r.look == 3 ? 0.5 : 1)
        for r in rows key=r.id:
          view position="absolute" left=5 top=5 width=10 height=10 z-index=(r.look == 1 ? 2 : 1) translate=`${r.x}px ${r.y}px`
        for r in rows key=r.id:
          view position="absolute" width=9 height=9 border="1px solid black" transition="translate 1s" translate=`${r.y}px ${r.x}px`
"##,
    )
    .unwrap();
    let (mut host, mut whole) = (booted(&plan), booted(&plan));
    whole.engine.tests.seed = crate::Seed::FullProjection;
    let mut spared = 0;
    for turn in 0..160 {
        // Two turns can compose before a revision takes them.
        let steps = [&["step"][..], &["step", "step"], &["rest"]][turn % 7 % 3];
        let before = host.engine.table_work().unwrap();
        let [shown, walked] = [&mut host, &mut whole].map(|host| {
            for step in steps {
                assert_eq!(host.apply(&Op::Press(step)), "(Queued, Accepted)");
            }
            present_next(host)
        });
        assert!(shown == walked, "turn {turn} differs from the whole walk");
        let after = host.engine.table_work().unwrap();
        spared += u64::from(after.sites_projected - before.sites_projected < ROWS);
    }
    assert!(spared > 40, "{spared} turns projected few rows");
}

#[cfg(exact_native)]
#[test]
fn fixed_reader_dialog() {
    use exact_core_plan::{PlanRef, StyleColumn};
    let plan = contract::compile("component App\n  view\n    dialog id=\"sheet\"\n").unwrap();
    let links = exact_core_link::dynamic(StyleColumn::Ios);
    let used = links.admit(&plan).unwrap().used;
    let sites = super::Sites::<{ u32::MAX }>::new(PlanRef::new(plan), &used, links);
    if exact_core_plan::DIALOG_ROWS {
        assert!(sites.unwrap().has_dialogs());
    } else {
        assert!(matches!(sites, Err(e) if e.contains("dialog rows are missing")));
    }
}

#[cfg(exact_native)]
#[test]
fn fixed_reader_timeline() {
    let mut paint = exact_core_plan::paint::PaintInputs::default();
    paint.timeline.source = 1;
    let row = crate::carried::keyframe_anim_row(1, || None, Some(&paint));
    if exact_scene::motion::KEYFRAME_WIRE {
        assert!(row.unwrap().is_some());
    } else {
        assert!(matches!(row, Err(e) if e.contains("KeyframeAnim")));
    }
}

#[cfg(all(exact_native, not(any(exact_android_canvas, exact_host_appkit))))]
#[test]
fn a_closed_menu_publishes_the_caption_axis_separately_from_its_button() {
    use crate::failure_tests::{Host, Op};
    let plan = contract::compile(
        r#"component App:
  state stacked = true
  action turn:
    stacked = !stacked
  view:
    column:
      button "Turn" press=turn testId="turn"
      button "Folders" popovertarget="folders"
      column id="folders" role="menu" popover="auto":
        button press=turn popovertarget="folders" popovertargetaction="hide" display="flex":
          image "symbol:archive" aria-hidden=true
          column testId="caption" width=180 height=60 flex-direction=(stacked ? "column" : "row"):
            text "Archive"
            text "Folder"
"#,
    )
    .unwrap();
    let mut host = Host::new(&plan);
    host.apply(&Op::Open("/"));
    for stacked in [true, false, true] {
        let result = host.apply(&Op::Present);
        assert!(result.starts_with("taken"), "{result}");
        let caption = host.node("caption");
        let axis = host.scene.row::<exact_scene::Authored>(caption);
        assert_eq!(
            axis.is_some_and(|(row, _)| row.state & exact_scene::state::VERTICAL != 0),
            stacked
        );
        host.apply(&Op::Press("turn"));
    }
}
