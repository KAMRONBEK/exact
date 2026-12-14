//! The top app bar's colour moving to its "on scroll" colour and back, as
//! Compose's `TopAppBar` moves it: Material 3 1.4 gives the container colour
//! to `animateColorAsState` with the motion scheme's default effects spring
//! (`MotionSchemeKeyTokens.DefaultEffects`; the standard scheme's damping
//! ratio 1, stiffness 1600). Compose animates a colour in Oklab, each of
//! alpha, L, a and b a spring of its own that ends once it is within
//! `Spring.DefaultDisplacementThreshold` (0.01) of its target, and keeps its
//! velocity when its target changes. With reduced motion the colour changes at
//! once, as a Material app's does when animations are off.
use super::*;

/// `StandardMotionTokens.SpringDefaultEffectsStiffness`, damping ratio 1.
const STIFFNESS: f64 = 1600.0;
/// `Spring.DefaultDisplacementThreshold`, in each channel's own units.
const THRESHOLD: f64 = 0.01;
/// Longer than any colour spring at this stiffness runs, in milliseconds.
const LONGEST: f64 = 2000.0;

/// A colour as Compose animates it: alpha, then Oklab's L, a and b.
type Channels = [f64; 4];

fn channels([r, g, b, a]: [u8; 4]) -> Channels {
    let linear = [r, g, b].map(|c| exact_color::srgb_to_linear(f64::from(c) / 255.0));
    let [l, a2, b2] = exact_color::MixSpace::Oklab.from_linear_srgb(linear);
    [f64::from(a) / 255.0, l, a2, b2]
}

/// Back to sRGB, each channel coerced to its range as Compose's converter does.
fn color(c: Channels) -> [u8; 4] {
    let lab = [
        c[1].clamp(0.0, 1.0),
        c[2].clamp(-0.5, 0.5),
        c[3].clamp(-0.5, 0.5),
    ];
    let rgb = exact_color::MixSpace::Oklab.to_linear_srgb(lab);
    let byte = |v: f64| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let [r, g, b] = rgb.map(|v| byte(exact_color::linear_to_srgb(v)));
    [r, g, b, byte(c[0])]
}

/// The container colour on its way to `to`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::presenter) struct Lift {
    to: [u8; 4],
    target: Channels,
    /// Each channel's critically damped displacement from `target`,
    /// `(c1 + c2 t) e^(-ωt)` with `t` in seconds since `start`.
    c1: Channels,
    c2: Channels,
    start: f64,
    /// When every channel is within the threshold: Compose's estimated
    /// duration, after which the value is the target.
    end: f64,
    /// The instant the shell was last told a picture of it.
    pub(super) told: Option<f64>,
}

impl Lift {
    fn omega() -> f64 {
        STIFFNESS.sqrt()
    }

    /// From colour `from`, moving at `velocity` (per second, each channel),
    /// to `to`, starting at `now` (milliseconds).
    fn new(from: Channels, velocity: Channels, to: [u8; 4], now: f64) -> Self {
        let target = channels(to);
        let w = Self::omega();
        let c1: Channels = std::array::from_fn(|i| from[i] - target[i]);
        let c2: Channels = std::array::from_fn(|i| velocity[i] + w * c1[i]);
        let mut lift = Lift {
            to,
            target,
            c1,
            c2,
            start: now,
            end: now,
            told: None,
        };
        // The last millisecond at which a channel is still past the
        // threshold, as Compose's estimate finds it for each.
        let mut ms = LONGEST;
        while ms > 0.0
            && lift
                .displacement(ms / 1000.0)
                .iter()
                .all(|d| d.abs() < THRESHOLD)
        {
            ms -= 1.0;
        }
        lift.end = now + if ms > 0.0 { ms + 1.0 } else { 0.0 };
        lift
    }

    fn displacement(&self, t: f64) -> Channels {
        let decay = (-Self::omega() * t).exp();
        std::array::from_fn(|i| (self.c1[i] + self.c2[i] * t) * decay)
    }

    fn velocity(&self, t: f64) -> Channels {
        let w = Self::omega();
        let decay = (-w * t).exp();
        std::array::from_fn(|i| (self.c2[i] - w * (self.c1[i] + self.c2[i] * t)) * decay)
    }

    fn at(&self, now: f64) -> (Channels, Channels) {
        if self.done(now) {
            return (self.target, [0.0; 4]);
        }
        let t = (now - self.start).max(0.0) / 1000.0;
        let d = self.displacement(t);
        (
            std::array::from_fn(|i| self.target[i] + d[i]),
            self.velocity(t),
        )
    }

    /// The colour at `now`.
    pub(super) fn color(&self, now: f64) -> [u8; 4] {
        if self.done(now) {
            return self.to;
        }
        color(self.at(now).0)
    }

    /// Whether it has come to rest.
    pub(super) fn done(&self, now: f64) -> bool {
        now >= self.end
    }
}

impl<D: DataSource> Presenter<D> {
    /// The top bar was measured again: when its route's content crossed
    /// the scroll threshold, its colour moves from where it is to the new
    /// one. Anything else that changes its colour (a scheme, a palette, a
    /// route) changes it at once, as a Compose screen composed anew has it.
    pub(super) fn lift_top_bar(&mut self, old: Option<(ViewId, bool, [u8; 4])>) {
        let now = self.host.now();
        let still = self.bar_clock().1;
        let Some(new) = self.bars.top.as_ref() else {
            self.bars.lift = None;
            return;
        };
        let to = new.layout.container();
        let lift = self.bars.lift.filter(|l| !l.done(now));
        self.bars.lift = match old {
            Some((route, scrolled, from))
                if route == new.plan.route
                    && scrolled != new.plan.scrolled
                    && from != to
                    && !still =>
            {
                let (at, velocity) = lift.map_or((channels(from), [0.0; 4]), |l| l.at(now));
                Some(Lift::new(at, velocity, to, now))
            }
            _ => lift.filter(|l| l.to == to),
        };
    }

    /// The top bar's colour moves on: its picture is made again at each new
    /// instant of the clock while it moves, and once at rest.
    pub(super) fn lift_bars(&mut self) {
        let now = self.host.now();
        let Some(lift) = &mut self.bars.lift else {
            return;
        };
        if lift.done(now) {
            self.bars.lift = None;
            self.bars.revision += 1;
        } else if lift.told != Some(now) {
            lift.told = Some(now);
            self.bars.revision += 1;
        }
    }

    /// The colour the top bar is painted in while it moves.
    pub(super) fn lifted_top_bar(&self) -> Option<[u8; 4]> {
        let now = self.host.now();
        self.bars.lift.map(|l| l.color(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Material 3's light `surface` and `surfaceContainer` baseline.
    const SURFACE: [u8; 4] = [0xfe, 0xf7, 0xff, 255];
    const CONTAINER: [u8; 4] = [0xf3, 0xed, 0xf7, 255];

    #[test]
    fn a_colour_round_trips_through_oklab() {
        for c in [SURFACE, CONTAINER, [0x14, 0x12, 0x18, 255], [0, 0, 0, 0]] {
            assert_eq!(color(channels(c)), c);
        }
    }

    /// Critically damped from rest: it leaves at once, never overshoots,
    /// and ends when every channel is within 0.01 of its target, which for
    /// two colours this close is a few frames.
    #[test]
    fn the_spring_moves_monotonically_and_ends_at_its_estimate() {
        let lift = Lift::new(channels(SURFACE), [0.0; 4], CONTAINER, 1000.0);
        assert_eq!(lift.color(1000.0), SURFACE);
        let lightness = |now: f64| lift.at(now).0[1];
        let mut last = lightness(1000.0);
        for ms in 1..=200 {
            let now = 1000.0 + f64::from(ms);
            let l = lightness(now);
            assert!(l <= last && l >= channels(CONTAINER)[1], "{ms}: {l}");
            last = l;
        }
        // (1 + ωt) e^(-ωt) = 0.01 / ΔL, ω = 40/s: the lightness is the
        // widest channel apart, about 0.032.
        let d = channels(SURFACE)[1] - channels(CONTAINER)[1];
        let mut t = 0.0f64;
        while (1.0 + 40.0 * t) * (-40.0 * t).exp() * d >= THRESHOLD {
            t += 0.0001;
        }
        assert!(
            (lift.end - 1000.0 - t * 1000.0).abs() <= 1.5,
            "{} vs {t}",
            lift.end
        );
        assert!(lift.end - 1000.0 > 16.0, "longer than a frame");
        let between = lift.color(1016.0);
        assert!(between != SURFACE && between != CONTAINER, "{between:?}");
        assert!(lift.done(lift.end));
        assert_eq!(lift.color(lift.end), CONTAINER);
    }

    /// Turned back mid-way it keeps its velocity, as `Animatable` does: it
    /// still moves on toward the old target for a moment.
    #[test]
    fn a_new_target_keeps_the_velocity() {
        let (white, black) = ([255; 4], [0, 0, 0, 255]);
        let out = Lift::new(channels(white), [0.0; 4], black, 0.0);
        let (at, velocity) = out.at(10.0);
        assert!(velocity[1] < 0.0, "darkening");
        let back = Lift::new(at, velocity, white, 10.0);
        assert!(back.at(11.0).0[1] < at[1], "it carries on for a moment");
        assert_eq!(back.color(back.end), white);
    }

    #[test]
    fn colours_within_the_threshold_do_not_move() {
        let lift = Lift::new(channels(SURFACE), [0.0; 4], [0xfe, 0xf7, 0xfe, 255], 5.0);
        assert!(lift.done(5.0));
    }
}
