//! The HTTP sources declared with a `timeout` (LLP 1162.002).

use crate::{builder::PlanBuilder, Plan, SourcesId};

impl Plan {
    /// Whether any source limits its requests.
    pub fn has_timeouts(&self) -> bool {
        #[cfg(exact_timeouts)]
        {
            !self.timeouts.is_empty()
        }
        #[cfg(not(exact_timeouts))]
        {
            false
        }
    }

    /// The most milliseconds one request of `source` may take.
    pub fn request_timeout(&self, source: SourcesId) -> Option<u32> {
        #[cfg(exact_timeouts)]
        {
            let row = self.timeouts.iter().find(|row| row.source == source)?;
            Some(row.ms)
        }
        #[cfg(not(exact_timeouts))]
        {
            let _ = source;
            None
        }
    }

    #[cfg(exact_timeouts)]
    pub(crate) fn validate_timeouts(&self) -> Result<(), crate::PlanError> {
        let mut fetches = self.fetches.iter();
        for (i, row) in self.timeouts.iter().enumerate() {
            // Both tables are in source order, so one pass also refuses a repeated row.
            if row.ms == 0 || !fetches.any(|f| f.source == row.source) {
                return Err(crate::PlanError::BadReference {
                    table: "timeouts",
                    row: i as u32,
                    field: "source or ms",
                });
            }
        }
        Ok(())
    }
}

impl PlanBuilder {
    /// End a request of this HTTP source that has no whole answer after `ms`.
    pub fn timeout(&mut self, source: SourcesId, ms: u32) {
        #[cfg(exact_timeouts)]
        (self.plan.timeouts).push(crate::generated::TimeoutsRow { source, ms });
        #[cfg(not(exact_timeouts))]
        {
            let _ = (source, ms);
            unreachable!("this product was built without request limits");
        }
    }
}
