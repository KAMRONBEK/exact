//! Pull to refresh in a window (LLP 1271.005 D16): where a finger pans, and what a pull leaves to
//! the page.
use crate::{turns::position, Host, Input, Puller, Sources, Targets, Viewport};
use display::{bars::bars, Painted, Rect};
use std::sync::{Arc, Mutex};

/// The ports of the scrollers with `refresh`, and the elements and scroll bars that keep the press
/// of a finger.
#[derive(Default)]
struct Zones {
    ports: Vec<Rect>,
    keep: Vec<Rect>,
}

#[derive(Clone, Default)]
pub(crate) struct Slot(Arc<Mutex<Zones>>);

impl Targets {
    /// Whether a finger that goes down at a layout point pans the page. Elsewhere it is the mouse.
    pub fn pans(&self, x: i32, y: i32) -> bool {
        let zones = self.pulls.0.lock().unwrap();
        let over = |zone: &[Rect]| zone.iter().any(|rect| rect.contains(x, y));
        over(&zones.ports) && !over(&zones.keep)
    }
}

/// The finger that pans: where it went down and its last height, in pixels of the window.
#[derive(Clone, Copy)]
pub struct Finger {
    start: (i32, i32),
    y: i32,
}

/// What Windows reports of a pan.
#[derive(Clone, Copy, Default)]
pub struct Report {
    pub at: (i32, i32),
    pub begins: bool,
    /// The finger lifted. The pan can go on by its momentum.
    pub lifted: bool,
    pub ends: bool,
}

impl Finger {
    /// The travel since the last report. What lies where the finger went down follows it, also
    /// when it leaves that.
    pub fn pan(last: &mut Option<Self>, report: Report, dpi: u32) -> Input {
        let Report { at, .. } = report;
        let Self { start, y } = last
            .filter(|_| !report.begins)
            .unwrap_or(Self { start: at, y: at.1 });
        *last = (!report.ends).then_some(Self { start, y: at.1 });
        let puller = if report.lifted {
            Puller::Lifted
        } else {
            Puller::Finger
        };
        Input::Pull(
            start.0,
            start.1,
            (y - at.1) as f32 * 96. / dpi as f32,
            puller,
        )
    }
}

impl Viewport {
    pub(super) fn publish_pulls<C: Sources>(&self, host: &Host<C>, painted: &Painted) {
        if !host.has_pulls() {
            return;
        }
        let ports = painted.scrollers.iter();
        let ports = ports.filter(|port| host.hears_refresh(port.node));
        let ports = ports.map(|port| port.port).collect();
        let canvas = |_node: u32| {
            #[cfg(feature = "surfaces")]
            return self.surfaces.keeps_turns(_node);
            #[cfg(not(feature = "surfaces"))]
            false
        };
        let controls = painted.controls.iter();
        let keep = controls.filter(|c| canvas(c.node) || host.drags(c.node));
        #[cfg(feature = "pointers")]
        let keep = keep.chain(
            painted
                .pointers
                .iter()
                .map(|(c, _)| c)
                .filter(|c| host.follows_pointer(c.node)),
        );
        let keep = keep.map(|c| c.rect.intersect(c.clip));
        let bars = (painted.scrollers.iter())
            .flat_map(|port| bars(host.snapshot(), port).into_iter().flatten())
            .map(|(_, bar)| bar.track);
        let keep = keep.chain(bars).collect();
        *self.targets.pulls.0.lock().unwrap() = Zones { ports, keep };
    }
}

/// Let a pull take its travel. What it leaves turns the page or a canvas as a wheel does.
pub(super) fn pulled<C: Sources>(
    host: &mut Host<C>,
    view: Option<&Viewport>,
    input: Input,
) -> Result<Input, String> {
    if matches!(input, Input::Cancel) {
        host.drop_pull();
    }
    let Input::Pull(px, py, by, puller) = input else {
        return Ok(input);
    };
    let (x, y) = position(host, view, px, py);
    #[cfg(feature = "surfaces")]
    if view.is_some_and(|view| view.surfaces.takes_wheel(host, x, y)) {
        return Ok(Input::Wheel(px, py, by));
    }
    Ok(match host.pull(x, y, by, puller)? || by == 0. {
        true => Input::Tick,
        false => Input::Wheel(px, py, by),
    })
}
