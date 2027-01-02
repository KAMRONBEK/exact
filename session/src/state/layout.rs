use super::*;
use crate::api::Unmeasured;
use exact_core_engine::MenuMiss;
use exact_engine_api::MenuAt;
use exact_scene::Snapshot;

impl<E: Carries + crate::Resolved + crate::Provenance> State<E> {
    pub(super) fn configure_test(&mut self, op: Op) -> Answer {
        if self.test_work.is_none() {
            return Answer::Verdict(Verdict::AppRefused);
        }
        match op {
            Op::TestViewport(mut size, edges, folded, hinge, orientation) => {
                size.font = self.engine.read_engine().viewport_sample().font;
                self.resize(Op::TestViewport(size, edges, folded, hinge, orientation))
            }
            Op::TestPreference {
                ref name,
                ref value,
            } => {
                let verdict = self.engine.test_preference(name, value);
                self.absorb(None);
                if verdict == Verdict::Accepted {
                    self.journal_call(op);
                }
                Answer::Verdict(verdict)
            }
            _ => unreachable!(),
        }
    }

    pub(super) fn resize(&mut self, op: Op) -> Answer {
        let (verdict, arrival) = between::resize(&mut self.engine, &op, None);
        self.absorb(None);
        if verdict == Verdict::Accepted {
            let record = Between::Resize(op, arrival);
            self.between.push((self.journal.len(), record));
        }
        Answer::Verdict(verdict)
    }

    pub(super) fn layout(&mut self, measures: &[(String, String)]) -> Result<Vec<f64>, Unmeasured> {
        let nodes = measures
            .iter()
            .map(|(target, _)| self.test_node(target))
            .collect::<Result<Vec<_>, _>>()
            .map_err(Unmeasured::Absent)?;
        let engine = self.engine.read_engine();
        for (&node, (target, _)) in nodes.iter().zip(measures) {
            if let Some(why) = engine.unmeasured(node) {
                let remedy = format!("Measure {target:?} in a browser with `exact test web`.");
                return Err(Unmeasured::Unknown(format!("{why}. {remedy}")));
            }
        }
        self.measured(nodes, measures).map_err(Unmeasured::Absent)
    }

    pub(super) fn menu_reach(
        &self,
        node: u32,
        at: MenuAt,
        scrolled: bool,
    ) -> Result<bool, Unmeasured> {
        let absent = |why: &str| Err(Unmeasured::Absent(why.into()));
        match self.engine.read_engine().menu_reach(node, at, scrolled) {
            Ok(takes) => Ok(takes),
            Err(MenuMiss::Unfocusable) => {
                absent("the element cannot have the focus. Name a control, or give it `tabindex=0`")
            }
            Err(MenuMiss::Covered) => absent("the point is not on a visible part of the element"),
            Err(MenuMiss::Outside) => Err(Unmeasured::Unknown(
                "the point is outside the window, and only a browser scrolls the page. Use `exact test web`".into(),
            )),
            Err(MenuMiss::Unmeasured(why)) => {
                Err(Unmeasured::Unknown(format!("{why}. Use `exact test web`")))
            }
        }
    }

    fn measured(
        &mut self,
        nodes: Vec<u32>,
        measures: &[(String, String)],
    ) -> Result<Vec<f64>, String> {
        let (scene, scrolled) = self.scrolled_scene()?;
        nodes
            .into_iter()
            .zip(measures)
            .map(|(node, (target, dimension))| {
                let [x, y, w, h] = scrolled_frame(&scene, &scrolled, node)
                    .ok_or_else(|| format!("{target:?} has no layout box"))?;
                if scene.navigation_covered(node) {
                    return Err(format!("{target:?} is covered by another route"));
                }
                Ok(match dimension.as_str() {
                    "width" => w,
                    "height" => h,
                    "x" | "left" => x,
                    "y" | "top" => y,
                    "right" => x + w,
                    "bottom" => y + h,
                    "centerX" => x + w / 2.,
                    "centerY" => y + h / 2.,
                    "baseline" => {
                        let baseline = (scene.row::<exact_scene::Text>(node))
                            .and_then(|_| self.engine.read_engine().measured_baseline(node))
                            .ok_or_else(|| format!("{target:?} has no reported text baseline"))?;
                        y + f64::from(baseline)
                    }
                    _ => return Err(format!("unknown layout measurement {dimension:?}")),
                })
            })
            .collect()
    }

    fn scrolled_scene(&mut self) -> Result<(Snapshot, Offsets), String> {
        let tables = self
            .engine
            .resolved()?
            .ok_or("open the app before reading layout")?;
        let selected = self.engine.read_engine().selected_tab_orders();
        let scene = Snapshot::for_reading(tables, selected)?;
        Ok((scene, self.engine.scroll_offsets()))
    }

    /// What a finger in the middle of this box does: scroll it, or land on a node outside it.
    /// `None` if the box does not scroll, or if a node that the finger touches answers the drag
    /// itself.
    pub(super) fn scroll_drag(&mut self, node: u32, by: [f64; 2]) -> Option<Answer> {
        let engine = self.engine.read_engine();
        let horizontal = engine.test_scroll_horizontal(node)?;
        let by = engine.test_scroll_by(node, by)?;
        let path = match self.finger_path(node)? {
            Ok(path) => path,
            Err(blocked) => return Some(blocked),
        };
        let engine = self.engine.read_engine();
        let port = path.iter().position(|&at| at == node)?;
        let answered = path
            .iter()
            .enumerate()
            .any(|(i, &at)| engine.test_answers_drag(at, by, port.cmp(&i)));
        (!answered).then_some(Answer::TestScrollPort { horizontal, by })
    }

    /// The drag pans this element, unless another node under the finger can take it or hears it.
    pub(super) fn pan_drag(&mut self, node: u32, by: [f64; 2]) -> Option<Answer> {
        let path = match self.finger_path(node)? {
            Ok(path) => path,
            Err(blocked) => return Some(blocked),
        };
        let engine = self.engine.read_engine();
        let own = path.iter().position(|&at| at == node)?;
        let taken = path.iter().enumerate().any(|(i, &at)| {
            i != own && engine.test_answers_drag(at, by, own.cmp(&i))
                || i < own && engine.test_stops_pan(at)
        });
        (!taken).then_some(Answer::TestPans)
    }

    /// The nodes that a finger in the middle of this one touches, from the front one to the root,
    /// or what lies over it there. `None` if the middle is cut off.
    fn finger_path(&mut self, node: u32) -> Option<Result<Vec<u32>, Answer>> {
        let (scene, scrolled) = self.scrolled_scene().ok()?;
        let engine = self.engine.read_engine();
        let frame = |at| scrolled_frame(&scene, &scrolled, at);
        let up = |at| std::iter::successors(Some(at), |&at| scene.parent(at));
        let [x, y, w, h] = frame(node)?;
        let finger = [x + w / 2., y + h / 2.];
        let holds = |[x, y, w, h]: [f64; 4]| {
            (x..x + w).contains(&finger[0]) && (y..y + h).contains(&finger[1])
        };
        let clipped = |at| {
            let clip = scene.row::<exact_scene::ClipRect>(at);
            clip.zip(frame(at)).is_some_and(|((clip, _), [x, y, ..])| {
                let [left, top, w, h] = [clip.x, clip.y, clip.width, clip.height].map(f64::from);
                !holds([x + left, y + top, w, h])
            })
        };
        let touched = scene.paint_order().into_iter().rev().find(|&at| {
            frame(at).is_some_and(holds)
                && !up(at).skip(1).any(clipped)
                && engine.test_takes_finger(at)
        })?;
        let path: Vec<_> = up(touched).collect();
        if !path.contains(&node) {
            return Some(Err(Answer::TestScrollBlocked {
                node: touched,
                role: scene.role(touched)?.name().into(),
            }));
        }
        Some(Ok(path))
    }
}

/// How far the content of each scroller has travelled.
type Offsets = Vec<(u32, [f64; 2])>;

/// A scroller's content travels with its offset; its own box stays in place.
fn scrolled_frame(scene: &Snapshot, scrolled: &Offsets, node: u32) -> Option<[f64; 4]> {
    let (x, y, w, h) = scene.window_frame(node)?;
    let [mut x, mut y, w, h] = [x, y, w, h].map(f64::from);
    let mut at = node;
    while let Some(parent) = scene.parent(at) {
        if let Some((_, [across, down])) = scrolled.iter().find(|s| s.0 == parent) {
            (x, y) = (x - across, y - down);
        }
        at = parent;
    }
    Some([x, y, w, h])
}
