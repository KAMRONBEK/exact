//! The server recipe, independent of the client's record and retry machine.
use exact_engine_api::Reply;
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub(super) struct Request {
    pub id: String,
    pub owner: String,
    pub since: i64,
}
#[derive(Clone)]
pub(super) enum Decision {
    Working,
    Answer(Reply),
    Refused(Reply),
    Closed,
}
#[derive(Clone)]
pub(super) struct Entry {
    pub owner: String,
    pub until: i64,
    pub decision: Decision,
}

pub(super) trait Server {
    fn request(&mut self, request: &Request, now: i64) -> Option<Reply>;
    fn finish(&mut self, request: &Request, now: i64, refuse: bool) -> Reply;
    fn close(&mut self, request: &Request, now: i64) -> Reply;
    fn expire(&mut self, now: i64);
    fn work(&self) -> &[(String, String)];
    fn excludes_work(&self, request: &Request, now: i64) -> bool;
}

pub(super) struct Model {
    pub entries: BTreeMap<String, Entry>,
    pub log: Vec<(String, String)>,
    pub answer: Reply,
    pub within: i64,
}
impl Model {
    pub fn new(answer: Reply, within: i64) -> Self {
        Self { entries: BTreeMap::new(), log: vec![], answer, within }
    }
    fn remember(&mut self, request: &Request, now: i64, decision: Decision) {
        self.entries.insert(
            request.id.clone(),
            Entry {
                owner: request.owner.clone(),
                until: now.max(request.since).saturating_add(self.within),
                decision,
            },
        );
    }
}

pub(super) fn status(status: u16) -> Reply {
    Reply::Response { status, headers: vec![], body: vec![] }
}
pub(super) fn none() -> Reply {
    Reply::Response { status: 200, headers: vec![], body: b"null".to_vec() }
}
impl Server for Model {
    fn request(&mut self, request: &Request, now: i64) -> Option<Reply> {
        self.expire(now);
        if now >= request.since.saturating_add(self.within)
            && !self.entries.contains_key(&request.id)
        {
            return Some(status(409));
        }
        if let Some(entry) = self.entries.get(&request.id) {
            if entry.owner != request.owner {
                return Some(status(409));
            }
            return Some(match &entry.decision {
                Decision::Answer(reply) | Decision::Refused(reply) => reply.clone(),
                Decision::Working => status(409),
                Decision::Closed => status(422),
            });
        }
        self.remember(request, now, Decision::Working);
        None
    }
    fn finish(&mut self, request: &Request, now: i64, refuse: bool) -> Reply {
        if !self
            .entries
            .get(&request.id)
            .is_some_and(|e| e.owner == request.owner && matches!(e.decision, Decision::Working))
        {
            return self.request(request, now).unwrap_or_else(|| status(409));
        }
        let reply = if refuse { status(422) } else { self.answer.clone() };
        if !refuse {
            self.log.push((request.id.clone(), request.owner.clone()));
        }
        self.remember(
            request,
            now,
            if refuse { Decision::Refused(reply.clone()) } else { Decision::Answer(reply.clone()) },
        );
        reply
    }
    fn close(&mut self, request: &Request, now: i64) -> Reply {
        self.expire(now);
        if let Some(entry) = self.entries.get(&request.id) {
            if entry.owner != request.owner {
                return status(409);
            }
            match &entry.decision {
                Decision::Working => return status(409),
                Decision::Answer(reply) => return reply.clone(),
                Decision::Refused(_) | Decision::Closed => return none(),
            }
        }
        if now >= request.since.saturating_add(self.within) {
            return status(409);
        }
        self.remember(request, now, Decision::Closed);
        none()
    }
    fn expire(&mut self, now: i64) {
        self.entries
            .retain(|_, entry| entry.until > now || matches!(entry.decision, Decision::Working));
    }
    fn work(&self) -> &[(String, String)] {
        &self.log
    }
    fn excludes_work(&self, request: &Request, now: i64) -> bool {
        !self.log.iter().any(|(id, _)| *id == request.id)
            && (self
                .entries
                .get(&request.id)
                .is_some_and(|e| matches!(e.decision, Decision::Refused(_) | Decision::Closed))
                || now >= request.since.saturating_add(self.within))
    }
}
