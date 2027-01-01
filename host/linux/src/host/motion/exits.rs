//! A removed subtree paints over the children of its surviving parent. Only the
//! pixels join the live frame, so no input or accessibility target survives.
use super::*;
use crate::navigation::Navigation;
use exact_core_engine::TerminalCompanion;
use exact_scene::Snapshot;
use std::sync::Arc;

pub struct Picture {
    pub scene: Snapshot,
    pub(crate) navigation: Navigation,
    pub companion: TerminalCompanion,
    pub effects: HashMap<u32, Effect>,
    pub pictures: HashMap<String, crate::Picture>,
    #[cfg(feature = "artwork")]
    pub drawings: crate::host::artwork::Drawings,
}

#[derive(Clone)]
pub struct Leaving {
    pub picture: Arc<Picture>,
    pub id: u32,
    pub parent: u32,
    pub effect: Effect,
    pub key: u64,
    address: Option<Arc<[u8]>>,
    /// How many animations the exit has.
    count: usize,
    end: f64,
    origin: [f64; 2],
    size: [f32; 2],
    fill: u32,
}

struct Ready {
    /// Another mount has taken its place, so its exit does not play.
    returned: bool,
    origin: [f64; 2],
    size: [f32; 2],
    fill: u32,
}

#[derive(Default)]
pub(super) struct Exits {
    picture: Option<Arc<Picture>>,
    ready: Vec<(u64, Ready)>,
    /// Where each box of the last revision stands in the page's code (LLP 1063 D4).
    pub addresses: HashMap<u64, Arc<[u8]>>,
    pub leaving: Vec<Leaving>,
}

pub(super) fn name(companion: &TerminalCompanion, id: u32) -> Option<&str> {
    companion
        .node(id)?
        .motion
        .as_ref()?
        .exit
        .as_deref()
        .filter(|text| *text != "none")
}

impl Exits {
    pub(super) fn count(&self) -> usize {
        self.ready.len()
    }

    pub(super) fn remember(&mut self, key: u64, origin: [f64; 2], size: [f32; 2], fill: u32) {
        let returned = false;
        let ready = Ready {
            returned,
            origin,
            size,
            fill,
        };
        self.ready.push((key, ready));
    }

    /// Take the box that the mount with this address and parent brings back, and how many
    /// animations its exit plays: `None` when the last frame showed it at its place. `previous`
    /// counts the boxes of that frame.
    fn turn(
        &mut self,
        scene: &Snapshot,
        address: &[u8],
        parent: u32,
        previous: usize,
        now: f64,
    ) -> Option<(u64, Option<usize>)> {
        let generation = |s: &Snapshot, id| s.item(id).map(|i| i.node.generation);
        let same = |old: &Snapshot, id| generation(scene, id) == generation(old, id);
        let found = self.leaving.iter().position(|l| {
            l.end > now
                && l.parent == parent
                && l.address.as_deref() == Some(address)
                && same(&l.picture.scene, parent)
        });
        if let Some(at) = found {
            let l = self.leaving.remove(at);
            return Some((l.key, Some(l.count)));
        }
        // It went and came back between two frames.
        let old = &self.picture.as_ref()?.scene;
        let addresses = &self.addresses;
        let (key, ready) = self.ready[..previous].iter_mut().find(|(key, _)| {
            let id = *key as u32;
            addresses.get(key).is_some_and(|a| **a == *address)
                && old.parent(id) == Some(parent)
                && same(old, parent)
                && !same(old, id)
        })?;
        ready.returned = true;
        Some((*key, None))
    }

    /// Where the box stands. Only a new revision can change that.
    pub(super) fn address(
        &self,
        key: u64,
        same: bool,
        read: impl FnOnce() -> Option<Vec<u8>>,
    ) -> Option<Arc<[u8]>> {
        let known = self.addresses.get(&key).filter(|_| same).cloned();
        known.or_else(|| read().map(Into::into))
    }

    pub(super) fn save(
        &mut self,
        view: &crate::paint::View<'_>,
        navigation: &Navigation,
        effects: &HashMap<u32, Effect>,
        stale: bool,
    ) {
        if self.ready.is_empty() {
            self.picture = None;
            return;
        }
        let same = self
            .picture
            .as_mut()
            .filter(|p| p.scene.header.revision == view.snapshot.header.revision);
        if let Some(picture) = same.and_then(Arc::get_mut) {
            picture.effects.clone_from(effects);
            if stale {
                picture.navigation.clone_from(navigation);
                picture.capture(view, &self.ready);
            }
            return;
        }
        let mut picture = Picture {
            scene: view.snapshot.clone(),
            navigation: navigation.clone(),
            companion: view.companion.clone(),
            effects: effects.clone(),
            pictures: HashMap::new(),
            #[cfg(feature = "artwork")]
            drawings: Default::default(),
        };
        picture.capture(view, &self.ready);
        self.picture = Some(Arc::new(picture));
    }

    pub(super) fn next(&self) -> Option<f64> {
        self.leaving.iter().map(|l| l.end).reduce(f64::min)
    }
}

impl Picture {
    /// As [`crate::Host::apart`].
    #[cfg(feature = "drawn-elsewhere")]
    pub fn apart(&self) -> Vec<u32> {
        crate::host::apart(&self.companion, &self.navigation, None)
    }

    // The decoder and the drawing tables forget a source when its last node goes.
    // Keep only artwork inside a box that can leave.
    fn capture(&mut self, view: &crate::paint::View<'_>, ready: &[(u64, Ready)]) {
        self.pictures.clear();
        #[cfg(feature = "artwork")]
        let drawings = {
            self.drawings.symbols.clear();
            self.drawings.vectors.clear();
            view.artwork.map(|(_, drawings)| drawings)
        };
        #[cfg(feature = "artwork")]
        let empty = drawings.is_none_or(|d| d.symbols.is_empty() && d.vectors.is_empty());
        #[cfg(not(feature = "artwork"))]
        let empty = true;
        if empty && view.pictures.is_empty() {
            return;
        }
        let mut pending: Vec<_> = ready.iter().map(|(key, _)| *key as u32).collect();
        while let Some(id) = pending.pop() {
            let Some(item) = view.snapshot.item(id) else {
                continue;
            };
            pending.extend(
                item.children
                    .iter()
                    .filter(|&&child| name(view.companion, child).is_none()),
            );
            #[cfg(feature = "artwork")]
            if let Some(drawings) = drawings {
                if let Some(symbol) = drawings.symbols.get(&id) {
                    self.drawings.symbols.insert(id, symbol.clone());
                }
                if let Some(parts) = drawings.vectors.get(&id) {
                    self.drawings.vectors.insert(id, parts.clone());
                }
            }
            let source = view
                .companion
                .node(id)
                .and_then(|m| m.image_source.as_deref());
            if let Some(source) = source {
                if let Some(bitmap) = view.pictures.get(source) {
                    self.pictures
                        .entry(source.to_owned())
                        .or_insert_with(|| bitmap.clone());
                }
            }
        }
    }
}

impl Motion {
    pub(crate) fn leaving(&self) -> &[Leaving] {
        self.exits.as_ref().map_or(&[], |e| &e.leaving)
    }

    /// Start a new mount from what its last one shows in its exit, and end that exit.
    pub(super) fn turn(&mut self, scene: &Snapshot, key: u64, address: &[u8], previous: usize) {
        let parent = scene.parent(key as u32);
        let (exits, now) = (self.exits.as_mut(), self.engine.now());
        let turned = parent.and_then(|parent| exits?.turn(scene, address, parent, previous, now));
        let Some((gone, count)) = turned else { return };
        if let Some(count) = count {
            let list = self.lists.get(&gone).map(|l| l.sample(&self.engine, gone));
            self.engine.turn_exit(gone, count, key, list.as_ref());
        } else {
            self.engine.stay(gone, key);
        }
        self.engine.remove(gone);
        self.lists.remove(&gone);
        if let Some(ends) = &mut self.ends {
            ends.cut(gone);
        }
    }

    pub(super) fn leave(
        &mut self,
        scene: &Snapshot,
        visible: impl Fn(u32) -> bool,
        plan: &Plan,
        density: (f32, f32),
        previous: usize,
    ) -> Result<bool, String> {
        let Some(exits) = self.exits.as_mut() else {
            return Ok(false);
        };
        let engine = &mut self.engine;
        let stays = |old: &Picture, id| {
            let generation = |s: &Snapshot| s.item(id).map(|i| i.node.generation);
            generation(scene) == generation(&old.scene)
        };
        let keeps = |old: &Picture, parent| stays(old, parent) && visible(parent);
        let mut redraw = !exits.leaving.is_empty();
        exits.leaving.retain(|l| {
            if !engine.is_still() && l.end > engine.now() && keeps(&l.picture, l.parent) {
                return true;
            }
            engine.remove(l.key);
            self.lists.remove(&l.key);
            if let Some(ends) = &mut self.ends {
                if l.end > engine.now() {
                    ends.cut(l.key);
                }
            }
            false
        });
        if let Some(old) = &exits.picture {
            // The motion walk visits the last child first.
            for (key, ready) in exits.ready.drain(..previous).rev() {
                let id = key as u32;
                let Some(parent) = old.scene.parent(id) else {
                    continue;
                };
                if ready.returned || engine.is_still() || stays(old, id) || !keeps(old, parent) {
                    continue;
                }
                let animation = name(&old.companion, id)
                    .and_then(|text| exact_core_plan::named_animations(plan, text))
                    .ok_or("cannot read -exact-exit-animation")?;
                let before = self
                    .ends
                    .as_ref()
                    .map(|_| tracks(engine, key, &SLOTS, self.lists.get(&key)));
                let end = engine
                    .play_exit(key, &animation)
                    .map_err(|why| format!("exit: {why:?}"))?;
                if end <= engine.now() {
                    continue;
                }
                if let (Some(ends), Some(before)) = (&mut self.ends, before) {
                    ends.cut(key);
                    ends.change(
                        key,
                        before,
                        tracks(engine, key, &SLOTS, self.lists.get(&key)),
                    );
                }
                exits.leaving.push(Leaving {
                    address: exits.addresses.get(&key).cloned(),
                    count: animation.0.len(),
                    picture: old.clone(),
                    id,
                    parent,
                    key,
                    end,
                    effect: Effect::default(),
                    origin: ready.origin,
                    size: ready.size,
                    fill: ready.fill,
                });
                redraw = true;
            }
        }
        exits.ready.retain(|&(key, _)| visible(key as u32));
        for l in &mut exits.leaving {
            let list = self.lists.get_mut(&l.key).map(|track| {
                track.present(engine);
                track.sample(engine, l.key).matrix()
            });
            l.effect = sample_effect(engine, l.key, l.size, l.origin, Some(l.fill), list, density);
            if engine
                .sampled_value(l.key, Property::Visibility)
                .is_some_and(|v| v.x == 0.)
            {
                l.effect.opacity = Some(0.);
            }
        }
        Ok(redraw)
    }
}

#[test]
fn a_whole_pixel_exit_needs_no_layer() {
    let source = r#"keyframes leave:
  to opacity=0 translate="100px 0"
component App:
  state shown = true
  action hide:
    shown = false
  view:
    column:
      button "Hide" testId="hide" press=hide
      if shown:
        box width=20 height=20 -exact-exit-animation="leave 1s linear"
"#;
    let plan = contract::compile(source).unwrap();
    let mut motion = Motion::of(&plan, |_| Ok(())).unwrap().unwrap();
    let mut host: Host = Host::boot_product(
        plan,
        "/",
        (),
        (),
        (200, 100),
        exact_linux_api::desktop_links(),
    )
    .unwrap();
    host.frame().unwrap();
    motion.follow(&host, (1., 1.)).unwrap();
    host.press(host.find("hide").unwrap()).unwrap();
    motion.follow(&host, (1., 1.)).unwrap();
    motion.advance(500.).unwrap();
    motion.follow(&host, (1., 1.)).unwrap();
    let effect = motion.leaving()[0].effect;
    assert!(effect.pose.is_none(), "{effect:?}");
    assert_eq!((effect.dx, effect.opacity), (50, Some(0.5)));
}

/// The exit has a first keyframe of its own and starts partway.
#[test]
fn an_element_that_returns_between_two_frames_goes_on_as_if_it_had_stayed() {
    for (entrance, start) in [("", 1.), (r#"animation="appear 1s linear both""#, 0.5)] {
        let source = format!(
            r#"keyframes appear:
  from opacity=0
keyframes leave:
  from opacity=0.8
  to opacity=0
component App:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column:
      button "Toggle" testId="toggle" press=toggle
      if shown:
        box testId="box" width=20 height=20 {entrance} -exact-exit-animation="leave 1s linear -200ms both"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let mut motion = Motion::of(&plan, |_| Ok(())).unwrap().unwrap();
        let links = exact_linux_api::desktop_links();
        let mut host: Host = Host::boot_product(plan, "/", (), (), (200, 100), links).unwrap();
        host.frame().unwrap();
        motion.follow(&host, (1., 1.)).unwrap();
        motion.advance(500.).unwrap();
        motion.follow(&host, (1., 1.)).unwrap();
        for _ in 0..2 {
            host.press(host.find("toggle").unwrap()).unwrap();
            host.frame().unwrap();
        }
        for more in [0., 0.25, 0.5] {
            motion.advance(500. + more * 1000.).unwrap();
            motion.follow(&host, (1., 1.)).unwrap();
            assert!(motion.leaving().is_empty(), "{:?}", host.find("box"));
            let shown = motion.effect(host.find("box").unwrap()).opacity;
            let expected = f64::min(start + more, 1.) as f32;
            assert!((shown.unwrap_or(1.) - expected).abs() < 0.01, "{shown:?}");
        }
    }
}
