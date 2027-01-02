//! The origin engine whose text the host's styled platform measures, over CoreEngine links.
use super::*;
use exact_core_engine::HostInputs;
use exact_core_plan::{Links, StyleColumn};

/// The secret names and HTTPS origins compiled into the local transport.
pub fn header_origins(plan: &Plan) -> Vec<(String, String)> {
    let mut pairs = Vec::new();
    for row in &plan.fetches {
        for (_, value) in plan.fetch_parts(row.headers) {
            for rest in value.split("{secret:").skip(1) {
                if let Some((name, _)) = rest.split_once('}') {
                    pairs.push((name.into(), plan.str(row.origin).to_owned()));
                }
            }
        }
    }
    pairs.sort_unstable();
    pairs.dedup();
    pairs
}

impl Collecting {
    /// Open a collection envelope with the host's styled measurer and explicit Core links.
    #[inline(always)]
    pub fn from_styled_selected(
        envelope: &[u8],
        session: u64,
        platform: Box<dyn StyledPlatform>,
        viewport: Viewport,
        links: Links,
        collection: CollectionLinks,
        origin: Origin,
    ) -> Result<Self, String> {
        let plan = collection
            .decode(envelope, Admission::Open)
            .map_err(|e| e.to_string())?;
        let selection = collection.select(plan)?;
        Self::from_styled_selection(selection, session, platform, viewport, links, origin)
    }

    /// Open with a checked durable startup selection, explicit Core links, and styled measurer.
    #[inline(always)]
    pub fn from_styled_selection(
        selection: SelectedCollection,
        session: u64,
        platform: Box<dyn StyledPlatform>,
        viewport: Viewport,
        links: Links,
        origin: Origin,
    ) -> Result<Self, String> {
        let inner = |plan: Plan, opened: &CollectionPlan| {
            for site in &opened.declaration().sites {
                links.check_code(&plan, site.argument)?;
            }
            let host = HostInputs {
                viewport,
                platform,
                column: links.style_column.unwrap_or(StyleColumn::Web),
            };
            CoreEngine::selected(plan, session, host, links)
        };
        Self::opened_selected(selection, session, viewport, origin, inner)
    }

    /// Open with a checked durable startup selection using dynamic Core links and styled measurer.
    #[cfg(not(exact_core_product))]
    pub fn from_styled_dynamic(
        selection: SelectedCollection,
        session: u64,
        platform: Box<dyn StyledPlatform>,
        viewport: Viewport,
        origin: Origin,
    ) -> Result<Self, String> {
        let inner = |plan: Plan, opened: &CollectionPlan| {
            let host = HostInputs {
                viewport,
                platform,
                column: StyleColumn::Web,
            };
            // The local Mac carrier needs sealed handles even for a write-only plan.
            // It keeps the local clipboard adapter alongside the sealed request reader.
            #[cfg(any(test, feature = "local-headers"))]
            if opened.account_partition().is_none()
                && !exact_core_plan::secret_header_names(&plan).is_empty()
            {
                let links = exact_core_link::development(&plan, host.column, true)
                    .with_clipboard_writer(exact_core_plan::clipboard_writer_required(&plan));
                let mut engine = CoreEngine::selected(plan, session, host, links)?;
                engine.use_local_header_seal();
                return Ok(engine);
            }
            CoreEngine::new_origin(plan, session, host, opened.needs_account_classification())
        };
        #[allow(unused_mut)]
        let mut collection = Self::opened_selected(selection, session, viewport, origin, inner)?;
        #[cfg(exact_native)]
        collection.engine.select_dialog_commands()?;
        Ok(collection)
    }
}

#[cfg(test)]
#[path = "styled_tests.rs"]
mod tests;
