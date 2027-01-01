//! Which calls a module stream of the actor belongs to. The turn that opens one need not be a
//! turn of its reader: a timer, a socket or the reply to another call can let the reader go on.
use super::*;

impl IbexActorRuntime {
    /// The calls that can have opened the stream of this request, which the last turn made. The
    /// stream ends with the last of them. Empty for another request, and for a stream that is
    /// closed or that no call waits for.
    ///
    /// Until a call first waits in its own turn, only it runs. Later in the turn, and in any
    /// other turn, a promise can have let any call go on, also one that reads another stream.
    pub fn stream_callers(&self, operation: &ActorOperation) -> Vec<ActorTicket> {
        let request = operation.1;
        let Some(realm) = self.realm.as_ref() else {
            return Vec::new();
        };
        let host = realm.local.as_ref();
        if !host.is_some_and(|host| host.borrow().reads(request)) {
            return Vec::new();
        }
        let (call, last) = self.own;
        let calls = || realm.pending.iter().map(|p| &p.ticket);
        let own = request <= last && calls().any(|ticket| ticket.id == call);
        let calls = calls().filter(|ticket| !own || ticket.id == call);
        calls.cloned().collect()
    }
}

impl Turn<'_> {
    /// The call of this turn has run up to its first wait.
    pub(super) fn waits(&mut self) {
        if let Some((host, last)) = &mut self.own {
            #[cfg(not(exact_no_actor_modules))]
            {
                host.borrow_mut().entering = false;
            }
            **last = host.borrow().last_request();
        }
    }
}
