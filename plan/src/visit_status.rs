//! The status of the request that each visit of a route's screen owns (LLP 1212 D2).
use crate::{Plan, ResourcesId, SlotsId};

/// What a compiler-owned root slot tells about the visits of one resource. The runner writes every
/// one but [`Self::Asks`] with the answer, in the order of the resource's members.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VisitStatus {
    /// The visits whose request is out.
    Pending,
    /// The visits whose last request failed.
    Failed,
    /// The visits whose answer is for what they ask now.
    Current,
    /// A `Failure` for each visit that [`Self::Failed`] lists.
    Failures,
    /// An action stores a visit here right before the `Refresh` that asks for this visit only.
    /// The runner takes it from there, so the slot never changes.
    Asks,
}

impl VisitStatus {
    const ALL: [Self; 5] = [
        Self::Pending,
        Self::Failed,
        Self::Current,
        Self::Failures,
        Self::Asks,
    ];

    /// The start of the slot's name. The name of the resource follows it.
    pub fn prefix(self) -> &'static str {
        match self {
            Self::Pending => "@visitPending:",
            Self::Failed => "@visitFailed:",
            Self::Current => "@visitCurrent:",
            Self::Failures => "@visitFailures:",
            Self::Asks => "@visitAsks:",
        }
    }
}

impl Plan {
    /// The status slots that the screens of an app read, with the resource of each.
    pub fn visit_status(&self) -> impl Iterator<Item = (SlotsId, ResourcesId, VisitStatus)> + '_ {
        self.slots.iter().enumerate().filter_map(|(at, slot)| {
            let name = self.str(slot.name);
            let (status, of) = VisitStatus::ALL
                .iter()
                .find_map(|s| Some((*s, name.strip_prefix(s.prefix())?)))?;
            let resource = self.resources.iter().position(|r| self.str(r.name) == of)?;
            Some((SlotsId(at as u32), ResourcesId(resource as u32), status))
        })
    }

    /// The slot that tells `status` of the visits of `resource`, if a screen reads it.
    pub fn visit_status_slot(&self, resource: ResourcesId, status: VisitStatus) -> Option<SlotsId> {
        self.visit_status()
            .find(|&(_, r, s)| r == resource && s == status)
            .map(|(slot, ..)| slot)
    }
}
