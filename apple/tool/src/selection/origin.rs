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
    pub list_selection: bool,
    pub collection: OriginCollection,
    pub code: exact_plan::code_links::Archive,
    pub localized: bool,
    pub system_spacing: bool,
}

impl OriginArchive {
    pub(crate) fn for_envelope(envelope: &[u8]) -> Result<Self> {
        let opened = open_collection(envelope)?;
        Ok(Self {
            localized: opened.plan().locale.is_some(),
            system_spacing: exact_core_plan::needs_system_spacing(opened.plan()),
            list_selection: exact_core_plan::lists::uses_selection(opened.plan()),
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
