//! What the session actor asks about the streams of its script.
use super::Host;

impl Host {
    /// Whether the script has the stream that this request opened.
    pub(crate) fn reads(&self, request: u64) -> bool {
        #[cfg(exact_script_streams)]
        return self.streams.contains_key(&request);
        #[cfg(not(exact_script_streams))]
        {
            let _ = request;
            false
        }
    }

    pub(crate) fn last_request(&self) -> u64 {
        self.next
    }
}
