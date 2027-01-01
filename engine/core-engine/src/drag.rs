//! In-process link transfers (LLP 1263.003 and LLP 1231.000 D21).
pub use super::transfer::{DropEffect, LiftStyle};
use super::{transfer, CoreEngine};
use exact_core::SlotId;
pub use exact_core_plan::native_tables::LiftBackground;
use exact_engine_api::Engine;
use exact_plan::EventKind;
use exact_scene::Target;
use exact_schema::PropId;
use std::sync::OnceLock;

// The desktop session number is window-local. Its first value can
// repeat in another window or after reloading the project.
#[derive(Default, Clone)]
pub(super) struct Owner(std::sync::Arc<()>);

impl PartialEq for Owner {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}
impl Eq for Owner {}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Site {
    node: u32,
    generation: u32,
    slot: SlotId,
}

#[derive(Clone, PartialEq, Eq)]
struct Mount {
    session: Owner,
    site: Site,
}

/// Public fields of a frozen link. Lists use the scene's URI component
/// encoding, one newline per entry. The private item stays in the engine.
#[derive(Debug, PartialEq, Eq)]
pub enum PublicOffer<'a> {
    Card {
        text: &'a str,
        html: &'a str,
        pictures: Option<&'a str>,
    },
    Files {
        paths: &'a str,
        names: &'a str,
    },
}

#[derive(Clone, PartialEq, Eq)]
pub struct DragSource {
    mount: Mount,
    offer: std::sync::Arc<transfer::Offer>,
    effect: DropEffect,
}

impl DragSource {
    pub fn text(&self) -> &str {
        &self.offer.payload[..self.offer.plain_end as usize]
    }

    /// The operation that a receiver performs. A move never has a public form.
    pub fn effect(&self) -> DropEffect {
        self.effect
    }

    /// What another application may read. `None` keeps the item in this session.
    pub fn public(&self) -> Option<PublicOffer<'_>> {
        let o = &self.offer;
        if o.html_end == 0 && !o.files {
            return None;
        }
        let assets = &o.payload[o.data_end as usize..o.assets_end as usize];
        Some(if o.files {
            PublicOffer::Files {
                paths: assets,
                names: &o.payload[o.assets_end as usize..],
            }
        } else {
            PublicOffer::Card {
                text: self.text(),
                html: &o.payload[o.plain_end as usize..o.html_end as usize],
                pictures: o.pictures.then_some(assets),
            }
        })
    }

    fn item(&self) -> (&str, &str) {
        let o = &self.offer;
        (
            &o.payload[o.html_end as usize..o.type_end as usize],
            &o.payload[o.type_end as usize..o.data_end as usize],
        )
    }
}

/// Eligibility in the displayed frame is advisory until release.
#[derive(Clone, PartialEq, Eq)]
pub struct DropReceiver {
    mount: Mount,
    policy: Option<(String, String)>,
    observes: bool,
    enabled: bool,
}
impl DropReceiver {
    pub fn declared(&self) -> bool {
        self.policy.is_some()
    }

    pub fn observes(&self) -> bool {
        self.observes
    }

    /// The `dropAccept` of a target that takes files from other applications now.
    pub fn files(&self) -> Option<&str> {
        let (accepted, _) = self.policy.as_ref().filter(|_| self.enabled)?;
        exact_core_plan::file_drop_filter(accepted).then_some(accepted)
    }

    /// The `dropAccept` of a target that takes a drop now.
    pub fn list(&self) -> Option<&str> {
        let (accepted, _) = self.policy.as_ref().filter(|_| self.enabled)?;
        Some(accepted)
    }

    fn takes(&self, kind: &str) -> bool {
        self.list()
            .is_some_and(|accepted| transfer::takes_outside(accepted, kind))
    }

    pub fn accepts(&self, source: &DragSource) -> bool {
        self.accepts_cached(source, &OnceLock::new())
    }

    fn accepts_cached(&self, source: &DragSource, encoded: &OnceLock<String>) -> bool {
        let (kind, data) = source.item();
        self.enabled
            && !kind.is_empty()
            && self.mount.session == source.mount.session
            && self.policy.as_ref().is_some_and(|(accepted, rejected)| {
                transfer::accepts(accepted, rejected, kind, || {
                    encoded.get_or_init(|| exact_route::encode_uri_component(data))
                })
            })
    }
}

/// The exact internal link shown during a hover.
#[derive(Clone, PartialEq, Eq)]
pub struct SpringLink {
    mount: Mount,
    path: String,
}

impl SpringLink {
    pub fn path(&self) -> &str {
        &self.path
    }
}

/// A drag can deliver at most once. Ending it consumes the worker's handle.
pub struct LocalDrag {
    source: DragSource,
    // The frozen item has one rejection id even as the destination changes.
    encoded: OnceLock<String>,
    released: bool,
    // The operation that a receiver of this session has performed.
    performed: DropEffect,
    destination: Option<u64>,
    previews: Previews,
}

/// The listeners that have heard an enter and no leave, each with its last point.
#[derive(Default)]
struct Previews<K = ()> {
    shown: Vec<(Site, [f64; 4], K)>,
    scratch: Vec<(Site, [f64; 4], K)>,
}

/// What another application drags over this session. The names of files stay with the host until it
/// has copied them, and a text stays there until the drop.
pub struct FileDrag {
    session: Owner,
    kind: &'static str,
    previews: Previews<&'static str>,
}

impl FileDrag {
    /// The types accepted at the current target, or the subset read at release.
    pub fn set_kind(&mut self, kind: &'static str) {
        self.kind = kind;
    }
}

/// What a listener hears of a drag.
struct Item<'a> {
    session: &'a Owner,
    kind: &'a str,
    data: &'a str,
    effect: DropEffect,
}

impl<'a> Item<'a> {
    fn local(source: &'a DragSource) -> Self {
        let (kind, data) = source.item();
        Self {
            session: &source.mount.session,
            kind,
            data,
            effect: source.effect,
        }
    }

    fn outside(session: &'a Owner, kind: &'static str) -> Self {
        Self {
            session,
            kind,
            data: "",
            effect: DropEffect::Copy,
        }
    }
}

impl CoreEngine {
    fn live_site(&self, node: u32) -> Option<Site> {
        let scene = self.view.scene.snapshot();
        let generation = scene.item(node)?.node.generation;
        let target = Target::new(scene.header.revision, node, generation);
        let slot = self.live_native_slot(target, true)?;
        Some(Site {
            node,
            generation,
            slot,
        })
    }

    fn matches_site(&self, session: &Owner, site: Site) -> bool {
        self.drag_owner.as_ref() == Some(session) && self.live_site(site.node) == Some(site)
    }

    fn live_accepts(&self, receiver: &DropReceiver, drag: &LocalDrag) -> bool {
        let m = &receiver.mount;
        if !receiver.accepts_cached(&drag.source, &drag.encoded)
            || !self.still_shown(&m.session, m.site)
            || !self.matches_site(&m.session, m.site)
        {
            return false;
        }
        let (kind, data) = drag.source.item();
        let reader = self.session.as_ref().unwrap().reader();
        reader.get(m.site.slot).is_some_and(|row| {
            transfer::with_drop_policy(&row.properties, |accepted, rejected| {
                transfer::accepts(accepted, rejected, kind, || {
                    drag.encoded
                        .get_or_init(|| exact_route::encode_uri_component(data))
                })
            }) == Some(true)
        })
    }

    fn drag_mount(&self, node: u32) -> Option<Mount> {
        Some(Mount {
            site: self.live_site(node)?,
            session: self.drag_owner.clone()?,
        })
    }

    pub fn spring_link(&self, node: u32) -> Option<SpringLink> {
        let mount = self.drag_mount(node)?;
        let session = self.session.as_ref()?;
        let slot = mount.site.slot;
        let reader = session.reader();
        let props = &reader.get(slot)?.properties;
        if props.flag(PropId::Springload as u16) != Some(true)
            || session.handler(slot, EventKind::Press).is_some()
            || session.core().computed_style(slot)?.interactive() == Some(false)
            || props.carried().is_some_and(|fields| {
                fields.get(PropId::Popovertarget as u16).is_some()
                    || fields.get(PropId::Popover as u16).is_some()
            })
        {
            return None;
        }
        let path = props
            .owned(exact_core::scene_delta::StringProperty::Href)
            .ok()??;
        (path.starts_with('/') && !path.starts_with("//")).then_some(SpringLink { mount, path })
    }

    fn drag_visit(&self) -> Option<(u64, String)> {
        let (routes, value) = self.session.as_ref()?.route()?;
        let router = routes.router(value)?;
        Some((exact_route::top(&router)?.id, router.tab))
    }

    fn active_drag(&self, drag: &LocalDrag) -> bool {
        let source = &drag.source.mount;
        !drag.released
            && match drag.destination {
                Some(visit) => {
                    self.drag_owner.as_ref() == Some(&source.session)
                        && self.session.as_ref().and_then(|s| {
                            let (routes, value) = s.route()?;
                            routes.top_visit(value)
                        }) == Some(visit)
                }
                None => self.matches_site(&source.session, source.site),
            }
    }

    /// Only this opening can carry the original drag into another visit.
    /// A public drag may navigate without gaining a local item.
    pub fn open_spring(
        &mut self,
        link: &SpringLink,
        mut local: Option<&mut LocalDrag>,
        claim: impl FnOnce() -> bool,
    ) -> Result<Option<u64>, String> {
        let Some((previous, tab)) = self.drag_visit() else {
            return Ok(None);
        };
        let Ok(expected) = exact_core_route::canonical_url(&self.plan, Some(&link.path)) else {
            return Ok(None);
        };
        let valid = |this: &Self| this.spring_link(link.mount.site.node).as_ref() == Some(link);
        if !valid(self) {
            return Ok(None);
        }
        if let Some(drag) = local.as_deref_mut() {
            if !self.active_drag(drag) {
                return Ok(None);
            }
            self.preview_drag(drag, &[])?;
            if !self.active_drag(drag)
                || !valid(self)
                || self.drag_visit().is_none_or(|(id, _)| id != previous)
            {
                return Ok(None);
            }
        }
        if !claim() || self.open(&link.path).is_err() {
            return Ok(None);
        }
        let Some((visit, _)) = self
            .drag_visit()
            .filter(|(v, c)| *v != previous && *c == tab && self.url == expected)
        else {
            return Ok(None);
        };
        if let Some(drag) = local {
            if self.drag_owner.as_ref() != Some(&drag.source.mount.session) {
                return Ok(None);
            }
            drag.destination = Some(visit);
        }
        Ok(Some(visit))
    }

    /// Read the current appearance without rebuilding the offered data.
    /// An appearance change alone does not publish a scene revision.
    pub fn lift_style(&self, node: u32) -> Option<LiftStyle> {
        let mount = self.drag_mount(node)?;
        let reader = self.session.as_ref()?.reader();
        transfer::lift(&reader.get(mount.site.slot)?.properties)
    }

    pub fn drag_source(&self, node: u32) -> Option<DragSource> {
        let mount = self.drag_mount(node)?;
        let reader = self.session.as_ref()?.reader();
        let props = &reader.get(mount.site.slot)?.properties;
        let offer = transfer::offer(props).ok()??;
        if (offer.files && (offer.pictures || offer.data_end != 0))
            || offer.payload[..offer.html_end as usize].contains('\0')
        {
            return None;
        }
        let source = DragSource {
            mount,
            offer: offer.into(),
            effect: transfer::effect(props),
        };
        let (kind, _) = source.item();
        (kind.is_empty() || (kind.starts_with("x-exact/") && kind.len() > 8)).then_some(source)
    }

    pub fn drop_receiver(&self, node: u32) -> Option<DropReceiver> {
        let generation = self.view.scene.snapshot().item(node)?.node.generation;
        let session = self.session.as_ref()?;
        let slot = session.shown_target(&self.view.numbers, node, generation)?;
        let observes = [
            EventKind::Dragenter,
            EventKind::Dragover,
            EventKind::Dragleave,
        ]
        .into_iter()
        .any(|event| session.handler(slot, event).is_some());
        let policy = transfer::drop_policy(&session.reader().get(slot)?.properties);
        if !observes && policy.is_none() {
            return None;
        }
        // A disabled receiver still shields the destination behind it.
        Some(DropReceiver {
            mount: Mount {
                session: self.drag_owner.clone()?,
                site: Site {
                    node,
                    generation,
                    slot,
                },
            },
            policy,
            observes,
            enabled: self.live_site(node).is_some(),
        })
    }

    pub fn begin_drag(&mut self, source: &DragSource) -> Result<Option<LocalDrag>, String> {
        let node = source.mount.site.node;
        if self.drag_source(node).as_ref() != Some(source) {
            return Ok(None);
        }
        self.companion_event(node, EventKind::Dragstart, None)?;
        Ok(Some(LocalDrag {
            source: source.clone(),
            encoded: OnceLock::new(),
            released: false,
            performed: DropEffect::None,
            destination: None,
            previews: Previews::default(),
        }))
    }

    /// The point contains viewport x and y followed by receiver x and y.
    pub fn drop_item(
        &mut self,
        drag: &mut LocalDrag,
        receiver: &DropReceiver,
        point: [f64; 4],
    ) -> Result<bool, String> {
        self.drop_item_if(drag, receiver, point, || true)
    }

    /// Claim a pending native release only after checking the mounted policy.
    pub fn drop_item_if(
        &mut self,
        drag: &mut LocalDrag,
        receiver: &DropReceiver,
        point: [f64; 4],
        claim: impl FnOnce() -> bool,
    ) -> Result<bool, String> {
        let active = self.active_drag(drag);
        drag.released = true;
        let m = &receiver.mount;
        if !active
            || !receiver.accepts_cached(&drag.source, &drag.encoded)
            || !self.matches_site(&m.session, m.site)
        {
            return Ok(false);
        }
        let session = self.session.as_ref().unwrap();
        if session.handler(m.site.slot, EventKind::Drop).is_none() {
            return Ok(false);
        }
        let (kind, data) = drag.source.item();
        let effect = drag.source.effect;
        let payload = session.reader().get(m.site.slot).and_then(|row| {
            transfer::payload(
                &row.properties,
                kind,
                data,
                point,
                EventKind::Drop,
                effect,
                &self.plan,
            )
        });
        let Some(payload) = payload.filter(|_| claim()) else {
            return Ok(false);
        };
        self.companion_event(m.site.node, EventKind::Drop, Some(payload))?;
        drag.performed = effect;
        drag.previews.shown.retain(|&(s, ..)| s != m.site);
        Ok(true)
    }

    fn still_shown(&self, session: &Owner, s: Site) -> bool {
        self.drag_owner.as_ref() == Some(session)
            && self
                .session
                .as_ref()
                .and_then(|sess| sess.shown_target(&self.view.numbers, s.node, s.generation))
                == Some(s.slot)
    }

    fn notify_drag(
        &mut self,
        item: &Item<'_>,
        s: Site,
        point: [f64; 4],
        event: EventKind,
    ) -> Result<(), String> {
        let owner = item.session;
        let present = if event == EventKind::Dragleave {
            self.still_shown(owner, s)
        } else {
            self.matches_site(owner, s)
        };
        let session = match present.then(|| self.session.as_ref()).flatten() {
            Some(session) if session.handler(s.slot, event).is_some() => session,
            _ => return Ok(()),
        };
        let value = session.reader().get(s.slot).and_then(|row| {
            transfer::payload(
                &row.properties,
                item.kind,
                item.data,
                point,
                event,
                item.effect,
                &self.plan,
            )
        });
        if let Some(value) = value {
            self.companion_event(s.node, event, Some(value))?;
        }
        Ok(())
    }

    /// The native hit supplies listeners from the innermost view outwards.
    /// A fresh enter precedes the first over even when the point is unchanged.
    pub fn preview_drag(
        &mut self,
        drag: &mut LocalDrag,
        path: &[(DropReceiver, [f64; 4])],
    ) -> Result<(), String> {
        let source = &drag.source;
        let eligible = self.active_drag(drag)
            && path
                .iter()
                .find(|(r, _)| r.declared())
                .is_some_and(|(r, _)| self.live_accepts(r, drag));
        let path = if eligible { path } else { &[] };
        let select = |r: &DropReceiver| {
            (!r.declared() || r.accepts_cached(source, &drag.encoded)).then_some(())
        };
        self.show_previews(&mut drag.previews, path, select, |()| Item::local(source))
    }

    fn show_previews<'a, K: Copy>(
        &mut self,
        previews: &mut Previews<K>,
        path: &[(DropReceiver, [f64; 4])],
        mut select: impl FnMut(&DropReceiver) -> Option<K>,
        item: impl Fn(K) -> Item<'a>,
    ) -> Result<(), String> {
        let mut next = core::mem::take(&mut previews.scratch);
        next.clear();
        for (site, point) in path {
            let m = &site.mount;
            if !site.observes || !point.iter().all(|n| n.is_finite()) {
                continue;
            }
            let Some(kind) = select(site) else { continue };
            if m.session == *item(kind).session && self.matches_site(&m.session, m.site) {
                next.push((m.site, *point, kind));
            }
        }
        for &(s, point, kind) in &previews.shown {
            if !next.iter().any(|&(n, ..)| n == s) {
                self.notify_drag(&item(kind), s, point, EventKind::Dragleave)?;
            }
        }
        for &(s, point, kind) in next.iter().rev() {
            let before = previews.shown.iter().find(|&&(b, ..)| b == s);
            if before.is_none() {
                self.notify_drag(&item(kind), s, point, EventKind::Dragenter)?;
            }
            if before.is_none_or(|&(_, p, _)| p != point) {
                self.notify_drag(&item(kind), s, point, EventKind::Dragover)?;
            }
        }
        previews.scratch = core::mem::replace(&mut previews.shown, next);
        Ok(())
    }

    pub fn begin_files(&self) -> Option<FileDrag> {
        self.begin_outside(transfer::FILES)
    }

    /// As [`Self::begin_files`]. `kind` is `Files`, or the types of a text separated by commas.
    pub fn begin_outside(&self, kind: &'static str) -> Option<FileDrag> {
        Some(FileDrag {
            session: self.drag_owner.clone()?,
            kind,
            previews: Previews::default(),
        })
    }

    /// Whether the app hears that the files of a drop on `receiver` could not be copied.
    pub fn hears_failed_drop(&self, receiver: &DropReceiver) -> bool {
        let m = &receiver.mount;
        self.matches_site(&m.session, m.site)
            && (self.session.as_ref())
                .is_some_and(|s| s.handler(m.site.slot, EventKind::Error).is_some())
    }

    /// As [`Self::preview_drag`]. The host has checked the files against each target in `path`.
    pub fn preview_files(
        &mut self,
        drag: &mut FileDrag,
        path: &[(DropReceiver, [f64; 4])],
    ) -> Result<(), String> {
        let kind = drag.kind;
        self.preview_outside(drag, path, |_| Some(kind))
    }

    /// Keep a preview for each listener with the types its own filter accepts. The same
    /// offer can give a parent text and a child both the text and a link.
    pub fn preview_outside(
        &mut self,
        drag: &mut FileDrag,
        path: &[(DropReceiver, [f64; 4])],
        mut select: impl FnMut(&str) -> Option<&'static str>,
    ) -> Result<(), String> {
        let target = path.iter().find(|(r, _)| r.declared());
        let eligible = target.is_some_and(|(r, _)| self.takes_outside(r, drag.kind));
        let path = if eligible { path } else { &[] };
        let accepted = |r: &DropReceiver| {
            if !r.declared() {
                return Some(drag.kind);
            }
            select(r.list()?).filter(|kind| r.takes(kind))
        };
        self.show_previews(&mut drag.previews, path, accepted, |kind| {
            Item::outside(&drag.session, kind)
        })
    }

    fn takes_outside(&self, receiver: &DropReceiver, kind: &str) -> bool {
        let m = &receiver.mount;
        receiver.takes(kind) && self.matches_site(&m.session, m.site)
    }

    /// Ends a drag on its target. `files` describes the copies as a file input does, or has one text
    /// for each type of the drag with a NUL between them. `None` says that reading them failed.
    /// Returns whether the app has them.
    pub fn drop_files(
        &mut self,
        mut drag: FileDrag,
        receiver: &DropReceiver,
        point: [f64; 4],
        files: Option<&str>,
    ) -> Result<bool, String> {
        let Site { node, slot, .. } = receiver.mount.site;
        let session = self.session.as_ref();
        let payload = files
            .filter(|_| self.takes_outside(receiver, drag.kind))
            .and_then(|data| {
                let reader = session?.reader();
                transfer::payload(
                    &reader.get(slot)?.properties,
                    drag.kind,
                    data,
                    point,
                    EventKind::Drop,
                    DropEffect::Copy,
                    &self.plan,
                )
            });
        let taken = payload.is_some();
        if taken {
            self.companion_event(node, EventKind::Drop, payload)?;
            let shown = &mut drag.previews.shown;
            shown.retain(|&(s, ..)| s != receiver.mount.site);
        }
        self.preview_files(&mut drag, &[])?;
        if files.is_none() && self.takes_outside(receiver, drag.kind) {
            let reason = exact_plan::Value::str(crate::input::controls::COPY_FAILED);
            self.companion_dispatch(node, EventKind::Error, None, &[reason])?;
        }
        Ok(taken)
    }

    pub fn end_drag(&mut self, drag: LocalDrag) -> Result<(), String> {
        self.end_drag_outside(drag, false)
    }

    /// `taken` says that another application took the public form. It never applies to a
    /// private item, which has none.
    pub fn end_drag_outside(&mut self, mut drag: LocalDrag, taken: bool) -> Result<(), String> {
        self.preview_drag(&mut drag, &[])?;
        let s = &drag.source.mount;
        if self.still_shown(&s.session, s.site) {
            let effect = if taken && !drag.released && drag.source.public().is_some() {
                DropEffect::Copy
            } else {
                drag.performed
            };
            let (kind, _) = drag.source.item();
            let files = exact_plan::Value::list(vec![]);
            let ended = transfer::record(kind, [0.; 4], files, vec![], effect);
            self.companion_event(s.site.node, EventKind::Dragend, Some(ended))?;
        }
        Ok(())
    }
}
