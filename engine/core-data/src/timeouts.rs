//! When an outstanding request has taken as long as its source allows (LLP 1162.002).
use super::*;

/// A deadline met later than this found the process stopped, so its reply may be waiting in
/// the system. It then gets `GRACE_MS`, once.
const LATE_MS: f64 = 100.;
const GRACE_MS: f64 = 1000.;

struct Limit {
    ticket: u64,
    at: f64,
    extended: bool,
}

/// A row outlives its request until the next limited request leaves.
#[derive(Default)]
pub(super) struct Limits(Vec<Limit>);

impl Limits {
    /// Count the limit of `work` from `now`, if its source has one.
    pub fn start<T>(&mut self, ticket: u64, work: &Work, now: f64, live: &FastMap<u64, T>) {
        let Work::Http(work) = work else { return };
        let Some(ms) = work.timeout else { return };
        self.0.retain(|row| live.contains_key(&row.ticket));
        self.0.push(Limit {
            ticket,
            at: now + f64::from(ms),
            extended: false,
        });
    }

    pub fn due(&self, live: impl Fn(u64) -> bool) -> Option<(f64, Due)> {
        (self.0.iter().filter(|row| live(row.ticket)))
            .map(|row| (row.at, Due::Timeout(row.ticket)))
            .min_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)))
    }

    /// Whether the request ends now. A deadline a running clock met late moves instead.
    pub fn ends(&mut self, ticket: u64, now: f64, running: bool) -> bool {
        let Some(row) = self.0.iter_mut().find(|row| row.ticket == ticket) else {
            return false;
        };
        let moves = running && !row.extended && now - row.at > LATE_MS;
        if moves {
            row.extended = true;
            row.at = now + GRACE_MS;
        }
        !moves
    }
}
