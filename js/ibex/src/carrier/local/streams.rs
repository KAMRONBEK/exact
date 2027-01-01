//! What the session actor asks about the streams of its script.
use super::Host;

impl Host {
    /// Whether the script has the stream that this request opened.
    pub(crate) fn reads(&self, request: u64) -> bool {
        self.streams.contains_key(&request)
    }

    pub(crate) fn last_request(&self) -> u64 {
        self.next
    }
}
