//! Gives each media element its player and hands the player's news to the page. The
//! decoder is behind [`Playback`], so a double can stand in for it on any host.
use super::{
    audio::{Admission, FrameRequest, State, Target, Turn},
    Display, MediaFiles, Sources,
};
use display::{AudioEvent, AudioTrack};
use std::{
    cell::RefCell,
    collections::BTreeMap,
    rc::Rc,
    sync::{mpsc, Arc, Mutex},
};

#[derive(Clone, Copy, Default)]
pub struct Video<'a> {
    pub cuts: Option<&'a str>,
    /// The video's box in pixels.
    pub room: (u32, u32),
    pub target: Target,
    pub part: Option<display::VideoPart>,
    /// The `object-fit` of the picture.
    #[cfg(feature = "video-feed")]
    pub fit: u32,
    /// An HLS stream starts at the sharpest rendition that fits the box.
    #[cfg(feature = "video-feed")]
    pub best: bool,
}

pub struct Playback {
    pub state: Arc<Mutex<State>>,
    pub signal: Arc<mpsc::SyncSender<()>>,
}

impl Playback {
    /// DirectComposition reports a lost device through WM_PAINT. A paused
    /// video has no next frame to wake the worker for a device check.
    pub fn expose(&self) {
        let state = self.state.lock().unwrap();
        if let Some(FrameRequest {
            target: Target::Visual(..),
            paused: Some(_),
            ..
        }) = state.frame_request(state.load)
        {
            let _ = self.signal.try_send(());
        }
    }

    pub fn update(
        &self,
        next: Option<&AudioTrack>,
        volume: Option<f64>,
        rate: Option<f64>,
        video: Option<Video<'_>>,
        minimized: bool,
        admission: Option<&mut Turn<'_>>,
        idle: impl FnOnce() -> bool,
    ) -> (Option<AudioEvent>, bool) {
        let mut state = self.state.lock().unwrap();
        state.video = video.is_some();
        #[cfg(feature = "video-feed")]
        let resized = {
            let Video {
                room, fit, best, ..
            } = video.unwrap_or_default();
            state.best = best;
            let resized = (state.room, state.fit) != (room, fit);
            state.fit = fit;
            resized
        };
        #[cfg(not(feature = "video-feed"))]
        let resized = false;
        let Video {
            room,
            target,
            part,
            cuts,
            ..
        } = video.unwrap_or_default();
        #[cfg(feature = "video-feed")]
        let replaced = state.select_cuts(cuts);
        #[cfg(not(feature = "video-feed"))]
        let replaced = false;
        state.room = room;
        let moved = state.place(target);
        let restored = state.minimized && !minimized;
        state.minimized = minimized;
        let changed = state.request_rate(rate) | state.update_playback(next, volume);
        // A plan can drop both bounds from a running timeline.
        let part = part
            .or_else(|| (cuts.is_some() || state.part.is_some()).then(display::VideoPart::default));
        let selected = state.part != part;
        state.part = part;
        if replaced
            || moved
            || selected
            || resized
            || restored
            || changed
            || state.ready()
            || (target != Target::Hidden && state.wants_still(state.load))
        {
            let _ = self.signal.try_send(());
        }
        let event = match admission {
            Some(gate) => gate.next(&mut state, idle),
            None => state.take_event(idle()),
        };
        (event, std::mem::take(&mut state.clear_picture))
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        self.state.lock().unwrap().update(None);
    }
}

/// The window's callbacks borrow the players weakly. The engine must close the
/// workers before leaving its thread scope, while the display still exists.
pub struct Players {
    active: Rc<RefCell<BTreeMap<u32, Playback>>>,
    feed: bool,
}

impl Players {
    pub fn connect<C: Sources>(display: &mut Display<C>, files: &MediaFiles) -> Self {
        #[cfg(feature = "video-feed")]
        let feed = matches!(files, MediaFiles::Online(..));
        #[cfg(not(feature = "video-feed"))]
        let feed = false;
        let active = Rc::new(RefCell::new(BTreeMap::<u32, Playback>::new()));
        if C::MEDIA_SEEK {
            let players = Rc::downgrade(&active);
            display.host.on_media_seek(move |track, seconds| {
                if let Some(players) = players.upgrade() {
                    for player in players.borrow().values() {
                        player.state.lock().unwrap().seek(track, seconds);
                    }
                }
            });
        }
        if C::VIDEO {
            let files = files.clone();
            let players = Rc::downgrade(&active);
            display.host.video_pictures_with(
                move |key| files.movie(key),
                Box::new(move |key| {
                    let players = players.upgrade()?;
                    let map = players.borrow();
                    map.values().find_map(|player| {
                        let mut state = player.state.lock().unwrap();
                        state.take_frame(key)
                    })
                }),
            );
        }
        Self { active, feed }
    }

    pub fn expose(&self) {
        for player in self.active.borrow().values() {
            player.expose();
        }
    }

    pub fn update<C: Sources>(
        &self,
        display: &mut Display<C>,
        minimized: bool,
        admission: Option<&Admission>,
        start: impl Fn() -> Playback,
        mut idle: impl FnMut() -> bool,
    ) -> std::result::Result<bool, String> {
        let companion = display.host.companion();
        let mut active = self.active.borrow_mut();
        let mut changes = Vec::new();
        let multiple = companion.audio.len() > 1;
        if multiple && !self.feed {
            return Err("Windows supports one active media element.".into());
        }
        // Player owns one system session across track changes. A feed instead
        // gives each visible row a worker and retires it when the row leaves.
        let wanted: &[u32] = &[0];
        #[cfg(feature = "video-feed")]
        let visible;
        #[cfg(feature = "video-feed")]
        let wanted = if self.feed {
            visible = display.active_videos();
            visible.as_slice()
        } else {
            wanted
        };
        active.retain(|node, _| {
            let keep = wanted.contains(node);
            if !keep {
                if let Some(track) = companion.audio.get(node) {
                    changes.push((track.clone(), None, true));
                }
            }
            keep
        });
        let mut turn = admission.map(Admission::turn);
        for &node in wanted {
            let player = active.entry(node).or_insert_with(&start);
            let track = if self.feed {
                companion.audio.get(&node)
            } else {
                companion.audio.values().next()
            };
            let settings = track.and_then(|t| companion.playback.get(&t.node));
            let video = track.map(|t| t.node).filter(|node| {
                let meta = companion.nodes.get(node);
                C::VIDEO && meta.is_some_and(|m| m.semantic_tag.as_deref() != Some("audio"))
            });
            let video = video.map(|node| {
                let room = display.box_size(node);
                let shown = display.host.presented().and_then(|p| p.video);
                let target = if room.0 == 0 || room.1 == 0 {
                    Target::Hidden
                } else if multiple {
                    // Only one DirectComposition target can own this window.
                    Target::Painter
                } else {
                    Target::for_video(shown.filter(|v| v.node == node), display.grid())
                };
                Video {
                    #[cfg(feature = "video-feed")]
                    cuts: companion.videos.get(&node).and_then(|v| v.cuts.as_deref()),
                    #[cfg(not(feature = "video-feed"))]
                    cuts: None,
                    room,
                    target,
                    part: settings.and_then(|s| s.part),
                    #[cfg(feature = "video-feed")]
                    fit: companion.nodes.get(&node).map_or(0, |n| n.object_fit),
                    #[cfg(feature = "video-feed")]
                    best: companion.videos.get(&node).is_some_and(|v| v.best),
                }
            });
            let timed = C::MEDIA_TIME || C::MEDIA_RATE || video.is_some_and(|v| v.part.is_some());
            let volume = settings.and_then(|s| s.volume);
            let rate = track
                .filter(|_| C::MEDIA_RATE)
                .map(|_| settings.and_then(|s| s.rate).unwrap_or(1.));
            let (event, clear) = player.update(
                track,
                volume,
                rate,
                video,
                minimized,
                turn.as_mut().filter(|_| timed),
                || timed && idle(),
            );
            if let Some(track) = track.filter(|_| clear || event.is_some()) {
                changes.push((track.clone(), event, clear));
            }
        }
        drop(turn);
        drop(active);
        let mut redraw = false;
        for (track, event, clear) in changes {
            if clear {
                #[cfg(feature = "video-feed")]
                display
                    .host
                    .forget_picture(&display::paint::video_key(&track));
                #[cfg(not(feature = "video-feed"))]
                display.host.forget_picture(&track.source);
                redraw |= display.host.stale();
            }
            if let Some(event) = event {
                display.host.audio_event(&track, event)?;
                redraw = true;
            }
        }
        Ok(redraw)
    }
}
