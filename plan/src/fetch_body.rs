use super::*;

impl Plan {
    /// Whether a JSON body carries parameter `name` of `row`. One that only a
    /// header names, such as a login token, is sent in that header alone.
    pub fn fetch_body_carries(&self, row: &FetchesRow, name: &str) -> bool {
        let names = |template: &str| {
            template
                .split('{')
                .skip(1)
                .any(|part| part.split_once('}').is_some_and(|(found, _)| found == name))
        };
        self.str(row.body) != "json"
            || names(self.str(row.url))
            || !self.fetch_parts(row.headers).any(|(_, value)| names(value))
    }
}
