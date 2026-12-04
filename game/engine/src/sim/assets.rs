//! Asset delivery and setup barriers.
use super::*;

impl<G: Game> Sim<G> {
    /// Whether setup is waiting for declared model bytes.
    pub fn is_loading(&self) -> bool {
        self.setup_pending
    }
    /// Drain first-sight model requests. Nondeclared meshes may pop in after tick zero.
    pub fn take_assets(&mut self) -> Vec<String> {
        if self.setup_pending && !self.assets_pending() {
            return Vec::new();
        }
        let revision = self.world.revision::<crate::Mesh>();
        let sprites_changed =
            crate::sprite::texture_names_changed(&self.world, &mut self.asset_sprite_names);
        // Present rewrites overrides every boundary: compare the names they hold.
        let overrides = override_textures(&self.world);
        let overrides_changed = overrides != self.asset_override_names;
        if overrides_changed {
            self.asset_override_names = overrides;
        }
        if revision != self.asset_mesh_revision || sprites_changed || overrides_changed {
            let names: Vec<_> = self
                .world
                .query::<&crate::Mesh>()
                .iter()
                .filter_map(|(_, mesh)| {
                    if let crate::Mesh::Asset(name) = mesh {
                        Some((name.clone(), ".model"))
                    } else {
                        None
                    }
                })
                .chain(
                    self.world
                        .query::<&crate::Sprite>()
                        .iter()
                        .map(|(_, s)| (s.texture.clone(), ".tex")),
                )
                .chain(
                    self.asset_override_names
                        .iter()
                        .map(|n| (n.clone(), ".tex")),
                )
                .collect();
            let mut roots: std::collections::BTreeSet<_> =
                names.iter().map(|(n, _)| n.clone()).collect();
            // Declared and streamed assets stay resident: one that leaves the
            // screen and returns is still Loaded, so a save never refuses for it.
            // Undeclared cosmetics retire when unshown, bounding their memory.
            roots.extend(G::ASSETS.iter().map(|n| (*n).to_owned()));
            roots.extend(G::STREAMED.iter().map(|n| (*n).to_owned()));
            roots.extend(self.world.assets.declared.iter().cloned());
            roots.extend(self.held.iter().cloned());
            if let Some(level) = G::LEVEL {
                roots.insert(level.name.into());
            }
            self.world.assets.retire(&roots);
            self.textures
                .retain(|n, _| self.world.assets.states.contains_key(n));
            for (name, suffix) in names {
                self.world.assets.request(&name);
                if !name.ends_with(suffix) {
                    self.asset_failed(&name, &format!("component requires a {suffix} name"));
                }
            }
            self.asset_mesh_revision = revision;
        }
        let assets = &mut *self.world.assets;
        let mut names: Vec<_> = assets
            .states
            .iter()
            .filter(|(n, s)| {
                (**s == crate::asset::AssetState::Pending || assets.redelivery.contains(*n))
                    && !assets.requested.contains(*n)
                    // A generated or cosmetic model has no payload: it is Pending
                    // only until its textures, requested by their own names, arrive.
                    && !(n.ends_with(".model")
                        && (assets.identities.contains_key(n.as_str())
                            || assets.cosmetic.contains(n.as_str())))
            })
            .map(|(n, _)| n.clone())
            .collect();
        // What setup and the first frame wait for goes first; streamed names last.
        if names.len() > 1 {
            let streamed: std::collections::BTreeSet<_> = G::STREAMED.iter().copied().collect();
            names.sort_by_cached_key(|n| {
                (streamed.contains(n.as_str()), !assets.required.contains(n))
            });
        }
        assets.requested.extend(names.iter().cloned());
        names
    }
    /// Renderer-only: the assets the renderer draws, including a model an
    /// entity keeps drawing until the one its `Mesh` names can draw. They stay
    /// resident while held; a change takes effect at the next `take_assets`.
    pub fn hold_assets(&mut self, names: &std::collections::BTreeSet<String>) {
        self.hold_assets_with(names, &[]);
    }
    /// Zero-allocation steady-state variant of [`Self::hold_assets`] that also
    /// holds static hook-declared texture names without cloning `names`.
    pub fn hold_assets_with(&mut self, names: &std::collections::BTreeSet<String>, extra: &[&str]) {
        let unchanged = names.iter().all(|n| self.held.contains(n))
            && extra.iter().all(|&n| self.held.contains(n))
            && self
                .held
                .iter()
                .all(|n| names.contains(n) || extra.contains(&n.as_str()));
        if unchanged {
            return;
        }
        self.held.clear();
        self.held.extend(names.iter().cloned());
        self.held.extend(extra.iter().map(|&n| n.to_owned()));
        self.asset_mesh_revision = u64::MAX;
        self.presented_at = None;
    }
    /// Drain names whose last cosmetic mesh reference disappeared.
    pub fn take_retired_assets(&mut self) -> Vec<String> {
        std::mem::take(&mut self.world.assets.retired)
    }
    /// Device-backed surfaces retain arriving texture payloads until upload.
    pub fn defer_assets(&mut self, defer: bool) {
        self.defer_assets = defer;
    }
    /// Renderer-only model feed; games receive World, whose reads enforce declarations.
    pub fn presentation_models(&self) -> impl Iterator<Item = (&str, &crate::asset::Model)> {
        self.world
            .assets
            .models
            .iter()
            .filter(|(n, _)| self.world.assets.states.contains_key(n))
            .map(|(n, m)| (n.as_str(), m.model.as_ref()))
    }
    /// Content remains Loaded after loss; only device preparation is invalidated.
    pub fn invalidate_device_assets(&mut self) -> Vec<String> {
        let assets = &mut *self.world.assets;
        assets.prepared.clear();
        let mut retry = Vec::new();
        for (name, state) in &assets.states {
            if *state == crate::asset::AssetState::Pending {
                assets.requested.remove(name);
            }
            if name.ends_with(".tex") && *state == crate::asset::AssetState::Loaded {
                assets.requested.remove(name);
                assets.redelivery.insert(name.clone());
                retry.push(name.clone());
                // The module must reopen this answered name even if the replacement
                // attached and prepared assets before failing again.
                assets.retired.push(name.clone());
            }
        }
        retry
    }
    /// Names still awaiting bytes, including recovery uploads.
    pub fn assets_pending(&self) -> bool {
        if self.setup_pending
            && self.world.assets.required.iter().any(|n| {
                matches!(
                    self.world.assets.states.get(n),
                    Some(crate::asset::AssetState::Failed(_))
                )
            })
        {
            return false;
        }
        self.world
            .assets
            .states
            .values()
            .any(|s| *s == crate::asset::AssetState::Pending)
            || !self.world.assets.redelivery.is_empty()
    }
    /// Every retained model and dependency prepared for the current device.
    pub fn device_assets_ready(&self) -> bool {
        (self.world.assets.states.keys()).all(|n| self.device_ready(n))
    }
    /// `name` needs nothing more of the device: not loaded, never on the
    /// device, or prepared.
    fn device_ready(&self, name: &str) -> bool {
        let assets = &self.world.assets;
        assets.states.get(name) != Some(&crate::asset::AssetState::Loaded)
            || name == crate::asset::TABLE_ASSET
            || name == crate::asset::SOUND_CATALOG
            || name.ends_with(".level.json")
            || name.ends_with(".sound")
            || assets.prepared.contains(name)
    }
    fn presented_key(&self) -> (crate::WorldId, [u64; 3]) {
        let w = &self.world;
        let revisions = [
            w.revision::<crate::Mesh>(),
            w.revision::<crate::Sprite>(),
            w.revision::<crate::MaterialOverrides>(),
        ];
        (w.id(), revisions)
    }
    /// Read again what the world presents ([`Self::presents`]) if its meshes,
    /// sprites or material overrides changed since the last read.
    pub fn refresh_presented(&mut self) {
        let key = self.presented_key();
        if self.presented_at.as_ref() == Some(&key) {
            return;
        }
        let w = &self.world;
        let mut presented: std::collections::BTreeSet<String> = (w.query::<&crate::Mesh>())
            .iter()
            .filter_map(|(_, mesh)| match mesh {
                crate::Mesh::Asset(name) => Some(name.clone()),
                _ => None,
            })
            .collect();
        presented.extend(
            w.query::<&crate::Sprite>()
                .iter()
                .map(|(_, s)| s.texture.clone()),
        );
        presented.extend(override_textures(w));
        presented.extend(self.held.iter().cloned());
        self.presented = presented;
        self.presented_at = Some(key);
    }
    /// Whether the world presents `name` now: a model an entity's `Mesh`
    /// names or the renderer still draws, a texture a sprite or a material
    /// override names, or a texture of such a model. Every name counts until
    /// [`Self::refresh_presented`] has read the world as it is. What it does
    /// not present (looks registered for later) a live renderer prepares
    /// after its first frame.
    pub fn presents(&self, name: &str) -> bool {
        let assets = &self.world.assets;
        self.presented_at.as_ref() != Some(&self.presented_key())
            || self.presented.contains(name)
            || (assets.dependents.get(name))
                .is_some_and(|models| models.iter().any(|m| self.presented.contains(m)))
    }
    /// `device_assets_ready` for what the world presents ([`Self::presents`]):
    /// what a live frame waits for.
    pub fn presented_assets_ready(&self) -> bool {
        if self.presented_at.as_ref() != Some(&self.presented_key()) {
            return self.device_assets_ready();
        }
        let assets = &self.world.assets;
        self.presented.iter().all(|n| {
            self.device_ready(n)
                && (assets.dependencies.get(n))
                    .is_none_or(|deps| deps.iter().all(|t| self.device_ready(t)))
        })
    }
    /// Every model and texture the world presents, and each model's textures,
    /// delivered and prepared for the current device: what a new picture
    /// ([`World::invalidate_presentation`], restore, restart) waits for.
    /// Stricter than [`Self::presented_assets_ready`], which lets content not
    /// yet delivered appear later. A failed name does not wait; it is reported
    /// by `asset_failures`, nor does a name the renderer still draws
    /// ([`Self::hold_assets`]) that this world does not have: that is the
    /// previous picture's. Call [`Self::refresh_presented`] first.
    pub fn presented_assets_resident(&self) -> bool {
        use crate::asset::AssetState;
        let assets = &self.world.assets;
        let resident = |n: &str| match assets.states.get(n) {
            Some(AssetState::Loaded) => self.device_ready(n),
            Some(AssetState::Failed(_)) => true,
            Some(AssetState::Pending) => false,
            None => self.held.contains(n),
        };
        self.presented.iter().all(|n| {
            resident(n)
                && (assets.dependencies.get(n)).is_none_or(|deps| deps.iter().all(|t| resident(t)))
        })
    }
    /// Whether `name` is prepared for the current device.
    pub fn is_prepared(&self, name: &str) -> bool {
        self.world.assets.prepared.contains(name)
    }
    /// Whether `name` is delivered and not retired: what a texture finished
    /// off the presenting thread may be installed as.
    pub fn is_loaded(&self, name: &str) -> bool {
        self.world.assets.states.get(name) == Some(&crate::asset::AssetState::Loaded)
    }
    /// Move texture payloads to the renderer; no CPU mip copy survives upload.
    pub fn take_textures(
        &mut self,
    ) -> std::collections::BTreeMap<String, crate::asset::TextureData> {
        std::mem::take(&mut self.textures)
    }
    /// A named preparation/upload completed, or failed without poisoning the surface.
    pub fn asset_prepared(&mut self, name: &str, result: Result<(), String>) {
        use crate::asset::AssetState;
        match result {
            Ok(()) => {
                self.world.assets.prepared.insert(name.into());
            }
            Err(reason) => {
                self.world.assets.states.insert(
                    name.into(),
                    AssetState::Failed(format!("asset `{name}`: {reason}")),
                );
            }
        }
        self.finish_assets(name);
    }
    /// A model's state follows its textures': re-derive only the model
    /// `touched` (a delivered or prepared name) is, and the models naming it
    /// as a texture (`Assets::dependents`). Re-deriving every model on every
    /// delivery made a world of hundreds of models quadratic to load (garden's
    /// 202: ~4 s of a web load).
    fn finish_assets(&mut self, touched: &str) {
        use crate::asset::AssetState;
        let assets = &mut *self.world.assets;
        let mut models = assets.dependents.get(touched).cloned().unwrap_or_default();
        if assets.dependencies.contains_key(touched) {
            models.push(touched.into());
        }
        for name in models {
            let Some(textures) = assets.dependencies.get(&name) else {
                continue;
            };
            if matches!(assets.states.get(&name), None | Some(AssetState::Failed(_))) {
                continue;
            }
            let failed = textures.iter().find_map(|n| match assets.states.get(n) {
                Some(AssetState::Failed(e)) => Some(e.clone()),
                _ => None,
            });
            let next = if let Some(reason) = failed {
                AssetState::Failed(reason)
            } else if textures
                .iter()
                .all(|n| assets.states.get(n) == Some(&AssetState::Loaded))
            {
                AssetState::Loaded
            } else {
                continue;
            };
            // Write only a change: a rewrite moves the states' revision.
            if assets.states.get(&name) != Some(&next) {
                assets.states.insert(name, next);
            }
        }
        if self.setup_pending && self.required_ready() {
            self.edits_admitted |= self.world.set_seen.get();
            self.world = Self::build(&self.args, self.world.assets.clone());
            self.world.set_seen.set(self.edits_admitted);
            self.setup_pending = false;
            self.asset_mesh_revision = u64::MAX;
            self.unframed = true;
            self.frame_first();
        }
    }
    /// `Assets::ready` resumed from the last required name found not ready:
    /// the names before it were ready when passed, so a load costs one pass
    /// over the required set, not one per delivery. A state can move back
    /// (a retired, re-requested name), so the whole set is checked once more
    /// before setup.
    fn required_ready(&mut self) -> bool {
        use crate::asset::AssetState;
        let assets = &self.world.assets;
        let unready = |n: &&String| {
            assets
                .states
                .get(n)
                .is_some_and(|s| *s != AssetState::Loaded)
        };
        let from = self.ready_hint.take();
        let next = match &from {
            Some(hint) => assets
                .required
                .range::<String, _>(hint.clone()..)
                .find(unready),
            None => assets.required.iter().find(unready),
        };
        if let Some(name) = next {
            self.ready_hint = Some(name.clone());
            return false;
        }
        from.is_none() || assets.ready()
    }
    /// Transport failure after the host's bounded retries.
    pub fn asset_failed(&mut self, name: &str, reason: &str) {
        self.world.assets.request(name);
        self.world.assets.redelivery.remove(name);
        self.world.assets.requested.insert(name.into());
        self.asset_prepared(name, Err(reason.into()));
    }
    /// Install a validated content result. Decoding belongs to the model adapter.
    pub fn deliver_asset(
        &mut self,
        name: &str,
        result: Result<crate::asset::Content, String>,
    ) -> Result<(), String> {
        use crate::asset::{AssetState, Content};
        if name == crate::asset::TABLE_ASSET {
            if let Ok(Content::Tables(text)) = &result {
                self.deliver_tables(text)?;
            } else {
                return Err("invalid tuning transaction".into());
            }
            self.world.assets.requested.insert(name.into());
            self.world.assets.redelivery.remove(name);
            self.finish_assets(name);
            return Ok(());
        }
        if self.world.assets.cosmetic.contains(name) {
            return Err(format!(
                "asset `{name}`: a cosmetic model has no payload; `Game::present` supplies it"
            ));
        }
        self.world.assets.request(name);
        self.world.assets.requested.insert(name.into());
        self.world.assets.redelivery.remove(name);
        let result = result.and_then(|content| match content {
            Content::Level(text) => self.deliver_level(name, text).map(|()| None),
            Content::SoundCatalog(catalog) => {
                self.deliver_sound_catalog(name, catalog).map(|()| None)
            }
            Content::Sound(sound) => self.deliver_sound(name, sound).map(|()| None),
            other => Ok(Some(other)),
        });
        match result {
            Ok(None) => {}
            Ok(Some(
                Content::Level(_)
                | Content::Sound(_)
                | Content::SoundCatalog(_)
                | Content::Tables(_),
            )) => unreachable!(),
            Ok(Some(Content::Texture(texture))) => {
                self.world
                    .assets
                    .states
                    .insert(name.into(), AssetState::Loaded);
                if self.defer_assets {
                    self.textures.insert(name.into(), texture);
                }
            }
            Ok(Some(Content::Model(model))) => {
                for texture in &model.textures {
                    self.world.assets.request(texture);
                    if self.world.assets.declared.contains(name) {
                        self.world.assets.required.insert(texture.clone());
                    }
                }
                self.world
                    .assets
                    .set_dependencies(name, model.textures.clone());
                self.world.assets.models.insert(name.into(), model.into());
            }
            Err(reason) => {
                self.asset_failed(name, &reason);
                return Err(format!("asset `{name}`: {reason}"));
            }
        }
        self.finish_assets(name);
        Ok(())
    }
}

/// The texture names `MaterialOverrides` show, sorted and once each.
fn override_textures(w: &crate::World) -> Vec<String> {
    let mut names: Vec<String> = w
        .query::<&crate::MaterialOverrides>()
        .iter()
        .flat_map(|(_, o)| o.0.iter())
        .flat_map(|o| o.textures.names().into_iter().flatten().map(str::to_owned))
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}
