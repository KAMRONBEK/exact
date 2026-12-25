use crate::stream::StreamQueue;
use exact_game_core::Tick;

/// Fixed 4-slot layer pool so interrupted crossfades ramp smoothly from instantaneous gain.
pub const MAX_LAYERS: usize = 4;

/// When a music transition activates on the mixer clock.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transition {
    Now,
    NextBar,
    LoopEnd,
}

/// Scheduled music command stamped on the mixer tick clock.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum MusicCommand {
    Play {
        track: usize,
        transition: Transition,
        fade_ticks: u32,
        gain: f32,
    },
    Stop {
        fade_ticks: u32,
    },
}

/// Exact integer floor tick-to-sample length matching `game/audio/src/command.rs:112`.
pub fn tick_frame_count(tick: Tick, rate: u32, hz: u32) -> usize {
    let first = (u128::from(tick.0) * u128::from(rate)) / u128::from(hz);
    let next = (u128::from(tick.0 + 1) * u128::from(rate)) / u128::from(hz);
    (next - first) as usize
}

/// Fixed-point `[0..=65536]` fade ramp avoiding cumulative floating-point drift.
#[derive(Clone, Copy, Debug)]
struct FixedRamp {
    start_q16: u32,
    target_q16: u32,
    elapsed_frames: u64,
    total_frames: u64,
}

impl FixedRamp {
    fn constant(gain: f32) -> Self {
        let q = to_q16(gain);
        Self {
            start_q16: q,
            target_q16: q,
            elapsed_frames: 0,
            total_frames: 0,
        }
    }

    fn current_q16(&self) -> u32 {
        if self.total_frames == 0 || self.elapsed_frames >= self.total_frames {
            return self.target_q16;
        }
        let s = i64::from(self.start_q16);
        let t = i64::from(self.target_q16);
        let num = (t - s) * (self.elapsed_frames as i64);
        (s + num / (self.total_frames as i64)).clamp(0, 65_536) as u32
    }

    /// This frame's gain; the next call gives the next frame's.
    fn next_gain(&mut self) -> f32 {
        let gain = (self.current_q16() as f32) * (1.0 / 65_536.0);
        if self.elapsed_frames < self.total_frames {
            self.elapsed_frames += 1;
        }
        gain
    }

    fn retarget(&mut self, target: f32, frames: u64) {
        self.start_q16 = self.current_q16();
        self.target_q16 = to_q16(target);
        self.elapsed_frames = 0;
        self.total_frames = frames;
    }

    fn finished_at_zero(&self) -> bool {
        self.target_q16 == 0 && (self.total_frames == 0 || self.elapsed_frames >= self.total_frames)
    }
}

fn to_q16(g: f32) -> u32 {
    let clamped = if g.is_finite() {
        g.clamp(0.0, 1.0)
    } else {
        0.0
    };
    exact_game_core::math::round(clamped * 65_536.0) as u32
}

struct Layer {
    track: usize,
    queue: StreamQueue,
    fade: FixedRamp,
}

struct PendingPlay {
    track: usize,
    transition: Transition,
    fade_ticks: u32,
    gain: f32,
    activate_at_frame: u64,
}

/// Bar/loop-aligned 4-slot streaming music scheduler running in lockstep with
/// `exact-game-audio::Mixer` ticks.
pub struct MusicScheduler {
    rate: u32,
    hz: u32,
    layers: Vec<Layer>,
    pending: Option<PendingPlay>,
    total_rendered_frames: u64,
    transitions_fired: u32,
    /// The tick [`Self::next_frame`] is handing out, how much of it is out, and the next.
    block: Vec<f32>,
    head: usize,
    next_tick: u64,
}

impl MusicScheduler {
    pub fn new(rate: u32, hz: u32) -> Self {
        Self {
            rate: rate.max(1),
            hz: hz.max(1),
            layers: Vec::with_capacity(MAX_LAYERS),
            pending: None,
            total_rendered_frames: 0,
            transitions_fired: 0,
            block: Vec::new(),
            head: 0,
            next_tick: 0,
        }
    }

    pub fn active_layers(&self) -> usize {
        self.layers.len()
    }

    pub fn transitions_fired(&self) -> u32 {
        self.transitions_fired
    }

    pub fn rendered_frames(&self) -> u64 {
        self.total_rendered_frames
    }

    /// Schedules a command (`Now`, `NextBar`, or `LoopEnd`). Replacing an un-fired
    /// pending transition cancels the superseded command cleanly.
    pub fn schedule(&mut self, cmd: MusicCommand, make_queue: impl FnOnce(usize) -> StreamQueue) {
        match cmd {
            MusicCommand::Stop { fade_ticks } => {
                self.pending = None;
                let fade_frames = self.ticks_to_frames(fade_ticks);
                for layer in &mut self.layers {
                    layer.fade.retarget(0.0, fade_frames);
                }
            }
            MusicCommand::Play {
                track,
                transition,
                fade_ticks,
                gain,
            } => {
                let trigger_offset = self.compute_trigger_offset(transition);
                if trigger_offset == 0 {
                    self.pending = None;
                    self.activate_layer(track, fade_ticks, gain, make_queue(track));
                } else {
                    self.pending = Some(PendingPlay {
                        track,
                        transition,
                        fade_ticks,
                        gain,
                        activate_at_frame: self
                            .total_rendered_frames
                            .saturating_add(trigger_offset),
                    });
                }
            }
        }
    }

    fn compute_trigger_offset(&self, transition: Transition) -> u64 {
        let Some(lead) = self.layers.last() else {
            return 0;
        };
        let hdr = lead.queue.header();
        let cur = lead.queue.cursor_frame();
        match transition {
            Transition::Now => 0,
            Transition::NextBar => {
                let bar = u64::from(hdr.frames_per_bar);
                let rem = cur % bar;
                if rem == 0 {
                    bar
                } else {
                    bar - rem
                }
            }
            Transition::LoopEnd => hdr.loop_end_frame.saturating_sub(cur),
        }
    }

    fn ticks_to_frames(&self, ticks: u32) -> u64 {
        (u128::from(ticks) * u128::from(self.rate) / u128::from(self.hz)) as u64
    }

    fn activate_layer(&mut self, track: usize, fade_ticks: u32, gain: f32, queue: StreamQueue) {
        let fade_frames = self.ticks_to_frames(fade_ticks);
        for layer in &mut self.layers {
            layer.fade.retarget(0.0, fade_frames);
        }
        if self.layers.len() >= MAX_LAYERS {
            // Drop the quietest fading-out slot to stay strictly bounded.
            if let Some((idx, _)) = self
                .layers
                .iter()
                .enumerate()
                .min_by_key(|(_, l)| l.fade.current_q16())
            {
                self.layers.remove(idx);
            }
        }
        let mut fade = if fade_frames == 0 {
            FixedRamp::constant(gain)
        } else {
            let mut r = FixedRamp::constant(0.0);
            r.retarget(gain, fade_frames);
            r
        };
        if fade_frames == 0 {
            fade.retarget(gain, 0);
        }
        self.layers.push(Layer { track, queue, fade });
        self.transitions_fired += 1;
    }

    /// Feeds buffered `EXM1` blobs into all active stream queues up to their credit caps.
    pub fn feed_all(&mut self, mut blob_for_track: impl FnMut(usize) -> &'static [u8]) {
        for layer in &mut self.layers {
            let _ = layer.queue.feed_from_blob(blob_for_track(layer.track));
        }
    }

    /// Feeds buffered `EXM1` blobs from a borrowed lookup closure into all active queues.
    pub fn feed_with<'a>(&mut self, mut blob_for_track: impl FnMut(usize) -> &'a [u8]) {
        for layer in &mut self.layers {
            let _ = layer.queue.feed_from_blob(blob_for_track(layer.track));
        }
    }

    /// The next stereo frame, for an output whose blocks are not whole ticks. It renders
    /// the ticks from zero itself: use it or [`Self::render_tick`], not both.
    pub fn next_frame(&mut self, mut make_queue: impl FnMut(usize) -> StreamQueue) -> [f32; 2] {
        while self.head == self.block.len() {
            let mut block = std::mem::take(&mut self.block);
            block.clear();
            self.render_tick(Tick(self.next_tick), &mut block, &mut make_queue);
            (self.block, self.head) = (block, 0);
            self.next_tick = self.next_tick.saturating_add(1);
        }
        self.head += 2;
        [self.block[self.head - 2], self.block[self.head - 1]]
    }

    /// Renders one exact tick (`tick_frame_count(tick, rate, hz)` stereo frames) into
    /// `out_stereo`, firing any `NextBar`/`LoopEnd` transition at the exact sample boundary.
    pub fn render_tick(
        &mut self,
        tick: Tick,
        out_stereo: &mut Vec<f32>,
        mut make_queue: impl FnMut(usize) -> StreamQueue,
    ) -> usize {
        let total = tick_frame_count(tick, self.rate, self.hz);
        let start_len = out_stereo.len();
        out_stereo.resize(start_len + total * 2, 0.0);
        let mut done = 0usize;
        while done < total {
            let remaining = total - done;
            let chunk = if let Some(ref pend) = self.pending {
                if self.total_rendered_frames >= pend.activate_at_frame {
                    let p = self.pending.take().unwrap();
                    let _ = p.transition;
                    self.activate_layer(p.track, p.fade_ticks, p.gain, make_queue(p.track));
                    continue;
                }
                let until = (pend.activate_at_frame - self.total_rendered_frames) as usize;
                remaining.min(until.max(1))
            } else {
                remaining
            };

            let slice = &mut out_stereo[start_len + done * 2..start_len + (done + chunk) * 2];
            for Layer { queue, fade, .. } in &mut self.layers {
                queue.render_with(chunk, || fade.next_gain(), slice);
            }
            self.layers.retain(|l| !l.fade.finished_at_zero());
            self.total_rendered_frames += chunk as u64;
            done += chunk;
        }
        total
    }
}

/// Mixes pre-clamp SFX (`Mixer::render_unclamped` with `BusId::MASTER = 1.0`) and
/// streaming music BEFORE multiplying by `master_gain` and clamping ONCE to `[-1.0, 1.0]`.
/// Avoids `f32::mul_add` for arm64 / wasm32 parity (LLP 1183.024 U1).
pub fn mix_pre_clamp(
    sfx_unclamped: &[f32],
    music_stereo: &[f32],
    music_bus_gain: f32,
    master_gain: f32,
    out_clamped: &mut Vec<f32>,
) -> u64 {
    let n = sfx_unclamped.len().min(music_stereo.len());
    out_clamped.clear();
    out_clamped.reserve(n);
    let mut clipped = 0u64;
    for i in 0..n {
        let m = music_stereo[i] * music_bus_gain;
        let combined = (sfx_unclamped[i] + m) * master_gain;
        if combined.abs() > 1.0 {
            clipped += 1;
        }
        out_clamped.push(combined.clamp(-1.0, 1.0));
    }
    clipped
}
