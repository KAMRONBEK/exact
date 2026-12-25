//! A real Core publication can be in flight while the reader moves on the last
//! acknowledged scene. Drive both native consumers from that same boundary.
use exact_core_engine::{CoreEngine, HostInputs};
use exact_engine_api::*;
use exact_scene::{ScrollExtent, ScrollPlacement, Snapshot, Target};
use std::io::{BufRead, BufReader, Write};
use std::process::{ChildStdin, ChildStdout, Command, Stdio};

struct Fixed;
impl StyledPlatform for Fixed {
    fn measure(&self, _: &exact_scene::text::Measurement<'_>) -> Metrics {
        Metrics::new(40., 16., 12.)
    }
}

struct Host(ChildStdin, BufReader<ChildStdout>);

struct Case {
    engine: CoreEngine,
    snapshot: Snapshot,
    list: u32,
    flight: Option<Revision>,
    expected: f64,
    raw: f64,
    shown: f64,
    errors: Vec<String>,
}

impl Case {
    fn new(start: f64, port: u32, height: u32, follow: bool) -> Self {
        let count = if height == 80 { 60 } else { 200 };
        let plan = contract::compile(&format!(r#"component App:
  state first = 0
  state extra = 0
  state edit = 0
  action splice:
    edit = 1
  action replace:
    edit = 2
    first = -2
  action grow:
    extra = 40
    first = -40
  state mixed = false
  action page:
    first = first - {page}
  action append:
    extra = 1
  action resize:
    first = -2
    mixed = true
  action trim:
    first = 8
  state added = 0
  action fork:
    first = -20
    extra = 20
    added = 20
  action wedge:
    extra = 40
    added = 40
  state swollen = false
  action burst:
    first = -2
    swollen = true
  view:
    column width="100%" height="100%":
      button "page" press=page testId="page"
      button "append" press=append testId="append"
      button "resize" press=resize testId="resize"
      button "trim" press=trim testId="trim"
      button "splice" press=splice testId="splice"
      button "replace" press=replace testId="replace"
      button "grow" press=grow testId="grow"
      button "fork" press=fork testId="fork"
      button "wedge" press=wedge testId="wedge"
      button "burst" press=burst testId="burst"
      list virtualized=true testId="list" width="100%" listStyle="none" estimated-item-height={height} height=(mixed ? 200 : {port}) scrollFollowEnd={follow}:
        for i in range({count} + extra - first) key=(edit == 1 && i + first <= 11 ? i + first - 1 : edit == 2 && i >= 18 && i <= 22 ? 200 + i : added > 0 && i + first >= 12 ? (i + first < 12 + added ? 1000 + i : i + first - added) : i + first):
          row width="100%" height=(mixed && i + first == 20 ? 60 : swollen && i + first == 20 ? 640 : {height}) testId=`row-${{i + first}}`
"#, page = if height == 80 {20} else {2})).unwrap();
        let mut engine = CoreEngine::new(
            &plan,
            1,
            HostInputs {
                viewport: Viewport {
                    width: 320.,
                    height: 800.,
                    font: 16.,
                },
                platform: Box::new(Fixed),
                column: if cfg!(exact_android_canvas) {
                    exact_core_plan::StyleColumn::Material
                } else {
                    exact_core_plan::StyleColumn::Ios
                },
            },
        )
        .unwrap();
        engine.set_list_placement(true, 1. / 3.);
        engine.open("/").unwrap();
        let mut case = Self {
            engine,
            snapshot: Snapshot::default(),
            list: 0,
            flight: None,
            expected: start,
            raw: start,
            shown: start,
            errors: vec![],
        };
        case.take();
        case.present();
        case.ack();
        case.list = case.find("list");
        case
    }

    fn find(&mut self, name: &str) -> u32 {
        let Ok(Answered::Node(Some(id))) = self.engine.sync(Question::Find {
            test_id: name.into(),
        }) else {
            panic!("missing {name}")
        };
        id
    }

    fn take(&mut self) {
        assert!(self.flight.is_none());
        self.flight = self.engine.take_revision().unwrap();
    }

    fn present(&mut self) {
        let revision = self.flight.take().unwrap();
        self.snapshot.apply(&revision).unwrap();
    }

    fn ack(&mut self) {
        let h = self.snapshot.header;
        assert_eq!(
            self.engine
                .acknowledge(Acknowledgement::new(h.session, h.revision, h.generation)),
            Verdict::Accepted
        );
    }

    fn event(&mut self, event: Event) {
        assert_eq!(self.engine.post(event), Verdict::Queued);
        assert_eq!(self.engine.run(), Verdict::Accepted);
    }

    fn send(&mut self, host: &mut Host, command: &str) {
        write!(host.0, "{command}").unwrap();
        if command.starts_with("open ") || command.starts_with("scene ") {
            write!(host.0, " |").unwrap();
            for &id in &self.snapshot.item(self.list).unwrap().children {
                let item = self.snapshot.item(id).unwrap();
                if !item.children.is_empty() {
                    let n = &item.node;
                    write!(host.0, " {} {} {} {}", id + 10, n.generation, n.y, n.height).unwrap();
                }
            }
        }
        writeln!(host.0).unwrap();
        loop {
            let mut line = String::new();
            assert_ne!(host.1.read_line(&mut line).unwrap(), 0, "{command}");
            let w: Vec<_> = line.split_whitespace().collect();
            let y = |i: usize| w[i].parse::<f64>().unwrap();
            let h = self.snapshot.header;
            let target = Target::new(
                h.revision,
                self.list,
                self.snapshot.item(self.list).unwrap().node.generation,
            );
            let (record, value) = match w[0] {
                "ack" => placement_observation(
                    h.session,
                    h.generation,
                    target,
                    [y(1) as u32, y(2) as u32, y(3) as u32],
                    y(4),
                    y(5),
                    y(6) != 0.,
                ),
                "scroll" => {
                    self.engine.set_scroll_interactive(y(3) != 0.);
                    scroll_observation(h.session, h.generation, target, y(1), y(2), y(4) != 0.)
                }
                "frame" => {
                    self.raw = y(1);
                    self.shown = y(2);
                    if (self.shown - self.expected).abs() > 1. / 3. {
                        self.errors.push(format!(
                            "{command}: shown {}, expected {}",
                            self.shown, self.expected
                        ));
                    }
                    return;
                }
                _ => panic!("{line}"),
            };
            self.event(Event::Observed { record, value });
            self.engine.set_scroll_interactive(false);
        }
    }

    fn deliver(&mut self, host: &mut Host, shift: f64) {
        let list = self.snapshot.item(self.list).unwrap();
        let visible: Vec<_> = list
            .children
            .iter()
            .filter_map(|&id| {
                let item = self.snapshot.item(id)?;
                let row = &item.node;
                let top = row.y as f64 - self.shown;
                (!item.children.is_empty()
                    && top < list.node.height as f64
                    && top + row.height as f64 > 0.)
                    .then_some((id, row.generation, top))
            })
            .collect();
        self.present();
        let (port, extent) = self.geometry();
        self.expected = (self.expected + shift).clamp(0., extent - port);
        let mut command = format!("scene {port} {extent}");
        if let Some((row, _)) = self.snapshot.row::<ScrollPlacement>(self.list) {
            if row.kind == 0 {
                self.expected = extent - port;
            }
            command += &format!(
                " {} {} {} {} {}",
                row.sequence, row.kind, row.input_epoch, row.run, row.total
            );
        }
        let list = self.snapshot.item(self.list).unwrap();
        let covered: f64 = list
            .children
            .iter()
            .filter_map(|&id| {
                let item = self.snapshot.item(id)?;
                let top = item.node.y as f64 - self.expected;
                let bottom = top + item.node.height as f64;
                (!item.children.is_empty()).then_some((bottom.min(port) - top.max(0.)).max(0.))
            })
            .sum();
        if covered < port - 1. / 3. {
            self.errors.push(format!(
                "{command}: only {covered} of {port} points mounted"
            ));
        }
        self.send(host, &command);
        // Check the surviving wrappers as well as the absolute offset. A
        // minority on the other side of a height change can move.
        if self.shown > 0. && self.shown < extent - port && self.expected != extent - port {
            let mut survivors = vec![];
            for (id, generation, old) in visible {
                let Some(new) = self.snapshot.item(id) else {
                    continue;
                };
                if new.node.generation != generation {
                    continue;
                }
                let top = new.node.y as f64 - self.shown;
                survivors.push((top - old).abs() <= 1. / 3.);
            }
            if !survivors.is_empty()
                && survivors.iter().filter(|&&same| same).count() <= survivors.len() / 2
            {
                self.errors
                    .push(format!("{command}: moved the majority of visible wrappers"));
            }
        }
    }

    fn geometry(&self) -> (f64, f64) {
        let port = self.snapshot.item(self.list).unwrap().node.height;
        let extent = self
            .snapshot
            .row::<ScrollExtent>(self.list)
            .unwrap()
            .0
            .height;
        (port.into(), extent.into())
    }

    fn drain(&mut self, host: &mut Host) {
        for _ in 0..12 {
            self.take();
            if self.flight.is_none() {
                self.send(host, "empty");
                self.take();
                if self.flight.is_none() {
                    return;
                }
            }
            self.deliver(host, 0.);
            self.ack();
        }
        panic!("placement did not retire");
    }

    fn run(mut self, host: &mut Host, steps: &str, finish: f64) -> Vec<String> {
        let (port, extent) = self.geometry();
        self.send(host, &format!("open {port} {extent} {}", self.raw));
        self.send(host, "range");
        self.drain(host);
        self.send(host, "begin");
        for word in steps.split_whitespace() {
            match word {
                "append" | "page" | "resize" | "trim" | "splice" | "replace" | "grow" | "fork"
                | "wedge" => {
                    let node = self.find(word);
                    self.event(Event::Press { node });
                    self.take();
                    assert!(self.flight.is_some());
                }
                "take" => self.take(),
                "drain" => self.drain(host),
                _ if word.starts_with('+') => {
                    let node = self.find(&word[1..]);
                    self.event(Event::Press { node });
                }
                "queue" | "lift" | "flush" | "range" => self.send(host, word),
                "ack" => self.ack(),
                _ if word.starts_with(['=', '~']) => {
                    self.deliver(host, word[1..].parse().unwrap());
                    if word.starts_with('=') {
                        self.ack();
                    }
                }
                _ => {
                    let (port, extent) = self.geometry();
                    self.expected =
                        (self.expected + word.parse::<f64>().unwrap()).clamp(0., extent - port);
                    self.send(host, &format!("move {word}"));
                }
            }
        }
        self.drain(host);
        if (self.raw - finish).abs() > 1. / 3. {
            self.errors
                .push(format!("rest {} expected {finish}", self.raw))
        }
        if self.errors.is_empty() && (finish == 2312. || finish == 3912.) {
            let id = self.find("row-9");
            let wrapper = self.snapshot.parent(id).unwrap();
            let y = self.snapshot.item(wrapper).unwrap().node.y as f64 - self.shown;
            assert!((y - 8.).abs() <= 1. / 3., "row 9 at {y}");
        }
        eprintln!("{steps} -> {} {:?}", self.raw, self.errors.first());
        self.errors
    }
}

pub fn exercise(command: &mut Command) {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut host = Host(
        child.stdin.take().unwrap(),
        BufReader::new(child.stdout.take().unwrap()),
    );
    let mut errors = vec![];
    for (start, port, height, follow, steps, finish) in [
        (
            1200.,
            380,
            80,
            false,
            "-3 flush page =1600 -485 flush drain lift queue",
            2312.,
        ),
        (
            1200.,
            380,
            80,
            false,
            "-3 flush page =1600 page =1600 -485 flush drain lift queue",
            3912.,
        ),
        (
            1200.,
            380,
            80,
            false,
            "-3 flush -485 lift queue drain page =1600",
            2312.,
        ),
        (
            1200.,
            380,
            80,
            false,
            "-4 flush page =1600 -204.333333 lift queue",
            2591.666667,
        ),
        (400., 200, 40, false, "splice -80 =40 lift queue", 360.),
        (
            400.,
            200,
            40,
            false,
            "page =80 splice -80 =40 lift queue",
            440.,
        ),
        (400., 200, 40, false, "replace 240 =0 lift queue", 640.),
        (7800., 200, 40, true, "grow =1600 -50 lift queue", 9350.),
        (
            7800.,
            200,
            40,
            true,
            "page =80 -50 flush 50 flush lift queue drain append =0",
            7920.,
        ),
        (0., 200, 40, false, "page =0 lift queue", 0.),
        (
            400.,
            200,
            40,
            false,
            "page =80 trim =-400 -200 lift queue",
            0.,
        ),
        // The reader moved up a row before an edit that splits the view. More
        // rows above the split are visible there than where Core published.
        (400., 200, 40, false, "-40 fork =800 lift queue", 1160.),
        (
            400.,
            200,
            40,
            false,
            "-40 wedge =0 lift queue drain append =0",
            360.,
        ),
        // A report after an edit anchors at its own rows.
        (
            700.,
            200,
            40,
            false,
            "append +burst ~0 170 flush ack take =680 lift queue",
            1550.,
        ),
        // Core stays at a reported start. Before that report the rows on
        // screen keep their place.
        (
            400.,
            200,
            40,
            false,
            "trim =-320 -300 resize =400 lift queue",
            400.,
        ),
        (
            400.,
            200,
            40,
            false,
            "trim =-320 -300 flush resize =0 lift queue",
            0.,
        ),
        (
            7800.,
            200,
            40,
            true,
            "append =0 range drain page =80 range drain lift queue",
            7920.,
        ),
        (
            7800.,
            200,
            40,
            true,
            "append =0 range drain page =80 range drain -500 lift queue",
            7380.,
        ),
        (100., 200, 40, false, "page =80 range -100 lift queue", 80.),
        (900., 300, 40, false, "20 resize 230 lift =100 queue", 1250.),
        // At 650 five of the eight visible rows precede or include row
        // 20. Its growth no longer moves the majority at delivery.
        (900., 300, 40, false, "20 resize -270 lift =80 queue", 730.),
        (
            7700.,
            200,
            40,
            false,
            "-50 page =80 trim =-400 -10 lift queue",
            7320.,
        ),
    ] {
        errors.extend(Case::new(start, port, height, follow).run(&mut host, steps, finish));
    }
    // Interleave a publication and its acknowledgement with each boundary
    // in a gesture. Core may still be measuring the next window on lift.
    for (edit, delta, finish) in [("resize", 100, 1250.), ("page", 80, 1230.)] {
        for delivery in 0..=5 {
            for acknowledgement in delivery..=5 {
                let mut steps = vec!["230", "flush", "range", "lift", "queue"];
                let scene = format!("~{delta}");
                steps.insert(acknowledgement, "ack");
                steps.insert(delivery, &scene);
                let order = format!("20 {edit} {}", steps.join(" "));
                errors.extend(Case::new(900., 300, 40, false).run(&mut host, &order, finish));
            }
        }
    }
    drop(host);
    assert!(child.wait().unwrap().success());
    assert!(errors.is_empty(), "{errors:?}");
}

#[cfg(all(target_os = "macos", not(any(exact_host_appkit, exact_android_canvas))))]
#[test]
fn shown_rows_on_uikit() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("main.swift");
    let harness = include_str!("../../../../apple/tool/tests/list/Placement.swift");
    let hooks = include_str!("../../../../apple/tool/src/build/list_placement.rs")
        .lines()
        .filter(|line| line.starts_with("@MainActor") && line.contains("Hook("))
        .collect::<Vec<_>>()
        .join("\n");
    let progress = include_str!("../../../../apple/list-placement/AppliedPlacement.swift");
    let host = include_str!("../../../../apple/list-placement/ListPlacement.swift")
        .replace("import UIKit", "");
    let replay = include_str!("../../../../apple/tool/tests/list/Shown.swift");
    std::fs::write(
        &script,
        format!("{harness}\n{hooks}\n{progress}\n{host}\n{replay}"),
    )
    .unwrap();
    exercise(
        Command::new("xcrun")
            .args(["swift", "-swift-version", "6"])
            .arg(script),
    );
}
