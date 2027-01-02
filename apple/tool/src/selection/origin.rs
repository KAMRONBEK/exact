use super::open_collection;
use crate::Result;
use exact_engine_origin::{notebook_write_stamps, CollectionLinks};
use exact_plan::collection::CollectionPlan;

/// The collection entries an origin product's archive compiles, decided from the plan by
/// the rule every host's selection follows ([`CollectionLinks::for_plan`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OriginCollection {
    /// Ascending primary key: the flat reader and entries.
    Flat,
    /// A declared order: the projected fold, window checks and store entries.
    Projected,
    /// The projected entries and Notebook's selected write entry.
    Notebook,
}

/// The envelope reader and the owned code representation compiled into its archive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct OriginArchive {
    pub header_secrets: bool,
    pub kept_mutations: bool,
    pub widget_values: bool,
    pub list_pins: bool,
    pub list_selection: bool,
    pub list_primary: bool,
    pub markdown_runs: bool,
    /// The app hears `resize` or `intersect`.
    pub geometry: bool,
    pub collection: OriginCollection,
    pub code: exact_plan::code_links::Archive,
    pub localized: bool,
    pub wall_clock: bool,
    pub page: bool,
    pub frame_counts: bool,
    pub root_settings: bool,
    pub bundle_version: bool,
    pub update_refusals: bool,
    pub system_spacing: bool,
    pub text_language: bool,
    pub box_edges: bool,
    pub scroll_clip: bool,
    pub hover_look: bool,
    pub focus_look: bool,
    pub scroll_zoom: bool,
    pub image_fade: bool,
    pub inset_clip: bool,
    pub button_subtitles: bool,
    pub text_size_limit: bool,
    pub text_line_ink: bool,
    pub conditional_pan: bool,
    pub slider_limits: bool,
    pub keyboard_context: bool,
    pub shared_labels: bool,
    pub suggestions: bool,
}

impl OriginArchive {
    pub(crate) fn for_envelope(envelope: &[u8]) -> Result<Self> {
        let opened = open_collection(envelope)?;
        Ok(Self {
            header_secrets: !exact_core_plan::secret_header_names(opened.plan()).is_empty(),
            kept_mutations: opened.plan().has_kept_mutations(),
            widget_values: false,
            markdown_runs: super::markdown_labels(opened.plan()),
            localized: exact_origin_state::time::reads_region(opened.plan()),
            wall_clock: exact_engine_origin::reads_wall_clock(&opened),
            page: exact_core_plan::host_facts::reads_window_visibility(opened.plan()),
            frame_counts: exact_core_plan::host_facts::reads_frames(opened.plan()),
            root_settings: opened.plan().root_settings_required(),
            update_refusals: exact_core_plan::host_facts::reads_delivery_refusal(opened.plan()),
            bundle_version: exact_core_plan::host_facts::reads_bundle_version(opened.plan()),
            system_spacing: exact_core_plan::needs_system_spacing(opened.plan()),
            conditional_pan: exact_core_plan::presentation::conditional_pan(opened.plan()),
            slider_limits: exact_core_plan::slider_limits(opened.plan()),
            keyboard_context: super::keyboard_context(opened.plan()),
            shared_labels: super::shared_labels(opened.plan()),
            suggestions: super::suggestions(opened.plan()),
            text_language: exact_core_plan::text_language(opened.plan()),
            box_edges: super::box_edges(opened.plan()),
            scroll_clip: exact_core_plan::scroll_clip_margin(opened.plan()),
            hover_look: exact_core_plan::hover_looks(opened.plan()),
            focus_look: crate::selection::focus_look(opened.plan()),
            scroll_zoom: exact_core_plan::max_zoom(opened.plan()),
            image_fade: exact_core_plan::image_fade(opened.plan()),
            inset_clip: exact_core_plan::inset::inset_clip(opened.plan()),
            button_subtitles: exact_core_plan::button_subtitles(opened.plan()),
            text_size_limit: exact_core_plan::text_size_limit(opened.plan()),
            text_line_ink: exact_core_plan::decoration_ink(opened.plan()),
            list_pins: exact_core_plan::lists::uses_pins(opened.plan()),
            list_selection: exact_core_plan::lists::uses_selection(opened.plan()),
            list_primary: opened.plan().has_list_primary(),
            geometry: exact_apple_stamp::classify::unlinked_geometry(opened.plan()).is_some(),
            code: exact_core_link::archive_code(opened.plan()),
            collection: OriginCollection::for_plan(&opened).check(opened)?,
        })
    }
}

impl OriginCollection {
    pub(super) fn for_plan(opened: &CollectionPlan) -> Self {
        if notebook_write_stamps(opened) {
            Self::Notebook
        } else if opened.declaration().projected_order().is_some() {
            Self::Projected
        } else {
            Self::Flat
        }
    }

    /// The generated registry calls the constructor exported only by its archive.
    pub(crate) fn constructor(self) -> &'static str {
        match self {
            Self::Flat => "exact_origin_links_create_flat",
            Self::Projected => "exact_origin_links_create_projected",
            Self::Notebook => "exact_origin_links_create_notebook",
        }
    }

    /// Refuse, by the collection's name, a plan whose declaration these entries do not carry.
    pub(crate) fn check(self, opened: CollectionPlan) -> Result<Self> {
        let links = match self {
            Self::Flat => CollectionLinks::FLAT,
            Self::Projected => CollectionLinks::FLAT.with_projected_order(),
            Self::Notebook => CollectionLinks::NOTEBOOK,
        };
        links.select(opened).map_err(|reason| {
            format!("{reason}; an Apple origin product carries the flat or the projected entries")
        })?;
        Ok(self)
    }

    /// The origin archive's Cargo features for this selection.
    pub(crate) fn features(self) -> &'static [&'static str] {
        match self {
            Self::Flat => &[],
            Self::Projected => &["--features", "projected-order"],
            Self::Notebook => &["--features", "notebook-write-stamps"],
        }
    }
}
