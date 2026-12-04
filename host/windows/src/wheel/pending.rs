use exact_runner::KeyModifiers;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Delta {
    Lines { x: f32, y: f32, counts: [u32; 2] },
    FineLines { x: f32, y: f32, counts: [u32; 2] },
    Pixels(f64, f64),
}

impl Delta {
    pub fn lines(x: f32, y: f32, counts: [u32; 2]) -> Self {
        if super::whole_lines(x, y) {
            Self::Lines { x, y, counts }
        } else {
            Self::FineLines { x, y, counts }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Report {
    pub at_ms: f64,
    pub position: (f32, f32),
    pub delta: Delta,
    pub modifiers: KeyModifiers,
    pub buttons: u32,
    // Winit supplies a phase, with no synthetic or momentum phase.
    pub phase: u8,
}

pub(crate) enum Delivery {
    Wheel(Run),
    Due(f64),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Run {
    pub report: Report,
    // A due turn already ran the ordinary pre-input advance at this time.
    pub advanced: bool,
}

#[derive(Default)]
pub(crate) struct Pending(Option<Run>);

impl Pending {
    pub fn waiting(&self) -> bool {
        self.0.is_some()
    }

    pub fn take(&mut self) -> Option<Run> {
        self.0.take()
    }

    pub fn accept<C>(
        &mut self,
        ctx: &mut C,
        mut report: Report,
        can_draw: bool,
        mut next_due: impl FnMut(&C) -> Option<f64>,
        mut deliver: impl FnMut(&mut C, Delivery),
    ) {
        let mut due = next_due(ctx).is_some_and(|due| due <= report.at_ms);
        if let Some(previous) = self.take() {
            debug_assert!(previous.report.at_ms <= report.at_ms);
            if let Some(delta) = (!due).then(|| previous.report.sum(report)).flatten() {
                report.delta = delta;
            } else {
                deliver(ctx, Delivery::Wheel(previous));
                // Delivering an earlier run can arm a deadline (such as a snap
                // or zoom quiet window) that is already due by `report.at_ms`.
                due |= next_due(ctx).is_some_and(|due| due <= report.at_ms);
            }
        }
        if due {
            deliver(ctx, Delivery::Due(report.at_ms));
        }
        let run = Run {
            report,
            advanced: due,
        };
        if can_draw {
            self.0 = Some(run);
        } else {
            deliver(ctx, Delivery::Wheel(run));
        }
    }
}

impl Report {
    // Chromium's WebMouseWheelEvent keeps the newest report's position and time.
    // https://chromium.googlesource.com/chromium/src/+/main/third_party/blink/common/input/web_mouse_wheel_event.cc#34
    fn sum(self, next: Self) -> Option<Delta> {
        if (self.modifiers, self.buttons, self.phase) != (next.modifiers, next.buttons, next.phase)
        {
            return None;
        }
        // Flush before accepting a report past the presenter's wheel quiet
        // window so deferred paint cannot merge two separate gestures.
        if !self.at_ms.is_finite()
            || !next.at_ms.is_finite()
            || next.at_ms >= self.at_ms + exact_painted::presenter::snap::WHEEL_SNAP_QUIET_MS
        {
            return None;
        }
        // Match delta units, precision (`Lines` vs `FineLines`), and arrival
        // scroll counts, as Chromium's `CanCoalesce` matches `delta_units` and
        // `has_precise_scrolling_deltas`. An effective zero after a nonzero run
        // must not advance its position or quiet-window timestamp, and opposite
        // reports must not cancel to silence.
        let combine_f32 = |a: (f32, f32), b: (f32, f32), counts: [u32; 2]| -> Option<(f32, f32)> {
            let s = (a.0 + b.0, a.1 + b.1);
            if !s.0.is_finite() || !s.1.is_finite() {
                return None;
            }
            let active =
                |(x, y): (f32, f32)| (counts[0] != 0 && x != 0.) || (counts[1] != 0 && y != 0.);
            (!active(a) || (active(b) && active(s))).then_some(s)
        };
        let combine_f64 = |a: (f64, f64), b: (f64, f64)| -> Option<(f64, f64)> {
            let s = (a.0 + b.0, a.1 + b.1);
            if !s.0.is_finite() || !s.1.is_finite() {
                return None;
            }
            let active = |(x, y): (f64, f64)| x != 0. || y != 0.;
            (!active(a) || (active(b) && active(s))).then_some(s)
        };
        match (self.delta, next.delta) {
            (
                Delta::Lines { x, y, counts },
                Delta::Lines {
                    x: dx,
                    y: dy,
                    counts: next_counts,
                },
            ) if counts == next_counts => {
                combine_f32((x, y), (dx, dy), counts).map(|(x, y)| Delta::Lines { x, y, counts })
            }
            (
                Delta::FineLines { x, y, counts },
                Delta::FineLines {
                    x: dx,
                    y: dy,
                    counts: next_counts,
                },
            ) if counts == next_counts => combine_f32((x, y), (dx, dy), counts)
                .map(|(x, y)| Delta::FineLines { x, y, counts }),
            (Delta::Pixels(x, y), Delta::Pixels(dx, dy)) => {
                combine_f64((x, y), (dx, dy)).map(|(sx, sy)| Delta::Pixels(sx, sy))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests;
