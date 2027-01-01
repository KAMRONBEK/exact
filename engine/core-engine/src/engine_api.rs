use super::*;

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32> Engine
    for CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    type Capability = Capability;

    fn info(capability: &Capability) -> CapabilityInfo {
        capability.info()
    }

    fn post(&mut self, event: Event) -> Verdict {
        self.sync_auth_fence();
        #[cfg(exact_native)]
        if !self.receiver.captured
            && self.view.sites.submit
            && matches!(&event, Event::Shown { input, .. } if matches!(**input, Event::Submit { .. }))
        {
            return self.enqueue(event, false, false);
        }
        #[cfg(not(exact_core_no_std))]
        let refusal = self.refuse_posted(&event);
        #[cfg(exact_core_no_std)]
        let refusal = self.refused_at_posting(&event);
        if let Some(refused) = refusal {
            return refused;
        }
        self.enqueue(event, false, false)
    }

    #[cfg(not(exact_core_no_std))]
    fn post_worker(&mut self, event: Event, arrival: Option<Arrival>) -> Result<Verdict, Event> {
        self.post_worker_input(event, arrival)
    }

    fn run(&mut self) -> Verdict {
        self.sync_auth_fence();
        let Some(queued) = self.queue.pop_front() else {
            return Verdict::Idle;
        };
        #[cfg(exact_back_fence_active)]
        let back_fence = self.advance_back_fence_on_pop();
        self.run_input(
            queued,
            #[cfg(exact_back_fence_active)]
            back_fence,
            #[cfg(not(exact_core_no_std))]
            None,
        )
    }

    fn sync(&mut self, question: Question) -> Result<Answered, Verdict> {
        self.drain();
        // The question reads the result the drained turns committed (LLP 1172.008.001 D2).
        #[cfg(any(exact_wakelock, feature = "development"))]
        {
            if question == Question::Wakelock {
                self.session.as_ref().ok_or(Verdict::Ended)?;
                self.refresh_wake(self.request_change(&self.wake));
                return Ok(Answered::Wakelock(self.wake.state()));
            }
        }
        let session = self.session.as_ref().ok_or(Verdict::Ended)?;
        match question {
            Question::Find { test_id } => self
                .test_target(&test_id)
                .map(|id| session.reader().number(id).ok_or(Verdict::AppRefused))
                .transpose()
                .map(Answered::Node),
            Question::Disabled { test_id } => Ok(Answered::Disabled(
                self.test_target(&test_id)
                    .map(|id| self.view.slot_disabled(&session.reader(), id)),
            )),
            Question::Text { node } => self.texts(node).map(Answered::Texts),
            #[cfg(not(exact_core_no_std))]
            Question::Sources => {
                #[cfg(exact_engine_development)]
                if self.inspect.dev.is_some() {
                    return Ok(Answered::Texts(self.dev_sources()));
                }
                Ok(Answered::Texts(
                    self.inspect
                        .sites
                        .as_ref()
                        .map_or_else(Vec::new, sites::DevelopmentSites::sources),
                ))
            }
            #[cfg(exact_core_no_std)]
            Question::Sources => Ok(Answered::Texts(Vec::new())),
            #[cfg(not(exact_core_no_std))]
            Question::Site { node } => {
                #[cfg(exact_engine_development)]
                if self.inspect.dev.is_some() {
                    return self
                        .dev_site(node)
                        .map(Answered::Site)
                        .ok_or(Verdict::AppRefused);
                }
                let id = self
                    .view
                    .numbers
                    .resolve(&session.reader(), node)
                    .ok_or(Verdict::AppRefused)?;
                let (_, site) = self
                    .view
                    .sites
                    .site(session.core(), id)
                    .ok_or(Verdict::AppRefused)?;
                let decl = site.declaration;
                self.inspect
                    .sites
                    .as_mut()
                    .and_then(|sites| sites.node_site(decl))
                    .map(Answered::Site)
                    .ok_or(Verdict::AppRefused)
            }
            #[cfg(exact_core_no_std)]
            Question::Site { .. } => Err(Verdict::AppRefused),
            #[cfg(exact_engine_development)]
            Question::SetToken { name, value } => self.edit_design_token(name, value),
            #[cfg(not(exact_engine_development))]
            Question::SetToken { .. } => Err(Verdict::AppRefused),
            // A product that binds no `wakelock` links no holders to answer from.
            Question::Wakelock => Err(Verdict::AppRefused),
        }
    }

    fn deliver(&mut self, capability: &Capability, reply: Reply) -> Verdict {
        self.sync_auth_fence();
        self.deliver_reply(capability, reply)
    }

    #[cfg(not(exact_core_no_std))]
    fn replay_delivery(
        &mut self,
        capability: &Capability,
        reply: Reply,
        arrival: Option<Arrival>,
    ) -> Verdict {
        self.sync_auth_fence();
        self.replay_delivered(capability, reply, arrival)
    }

    fn take_work(&mut self) -> Vec<Work<Capability>> {
        self.released_http()
    }

    fn take_cancelled(&mut self) -> Vec<Ticket> {
        self.cancelled_work()
    }

    /// Queued input runs first; a refused sample then leaves the viewport and publication.
    fn resize(&mut self, viewport: Viewport) -> Verdict {
        let result = self.resize_viewport::<false>(viewport, None);
        if result == Verdict::Idle {
            Verdict::Accepted
        } else {
            result
        }
    }

    #[cfg(exact_names_issuers)]
    fn take_measure_error(&mut self) -> Option<String> {
        self.log.measure_error.take()
    }

    #[cfg(not(exact_core_no_std))]
    fn resize_recorded(&mut self, vp: Viewport, at: Option<Arrival>) -> (Verdict, Option<Arrival>) {
        self.resize_recorded_viewport(vp, at)
    }

    fn acknowledge(&mut self, shown: Acknowledgement) -> Verdict {
        self.settle(shown, true)
    }

    fn refuse(&mut self, shown: Acknowledgement) -> Verdict {
        self.settle(shown, false)
    }

    fn open(&mut self, url: &str) -> Result<String, Refusal> {
        self.open_with_seed(url, None)
    }

    fn url(&self) -> String {
        self.url.clone()
    }

    fn turns(&self, from: u64) -> Vec<Turn> {
        self.log.since(&self.plan, from)
    }

    fn next_turn_index(&self) -> u64 {
        self.recorded()
    }

    fn forget_turns(&mut self, before: u64) {
        let forgotten = self.log.forget(before);
        #[cfg(exact_engine_development)]
        self.forget_dev_details(forgotten);
        #[cfg(not(exact_engine_development))]
        let _ = forgotten;
        if let Some(session) = &mut self.session {
            session.forget_outcomes();
        }
    }

    #[cfg(any(test, exact_names_issuers, exact_android_diagnostics))]
    fn next_limit(&mut self) -> Option<String> {
        if core::mem::take(&mut self.log.no_page) {
            return Some(NO_DOCUMENT_SCROLLER.into());
        }
        #[cfg(exact_drawing_limits)]
        if let Some(line) = self.view.sites.next_drawing_limit() {
            return Some(line);
        }
        let limits = self.log.refused.iter().filter_map(|(_, reason)| {
            let refusal::Reason::Action(action) = reason else {
                return None;
            };
            Some(action.message(&self.plan)).filter(|why| why.contains("IterationLimit"))
        });
        let keys = self.session.iter();
        let keys = keys.flat_map(|s| s.visible_keys_mismatches());
        let lines = limits.chain(keys).chain(self.log.unkept.iter().cloned());
        exact_core::layout_diagnostics! {
            let session = self.session.as_ref();
            let lines = lines.chain(session.and_then(refusal::unsettled_insets));
        }
        let mut lines = lines;
        lines.find(|why| self.log.limits.insert(why.clone()))
    }

    fn retire_step(&mut self) -> bool {
        self.retired = true;
        if self.session.is_some() {
            let retired = self.take_layout_retirement();
            self.session = None;
            #[cfg(not(exact_core_no_std))]
            self.calls.clear_decoder();
            self.closed = retired;
            #[cfg(any(exact_wakelock, feature = "development"))]
            self.wake.close();
            #[cfg(any(exact_window_requests, feature = "development"))]
            self.close_window_requests();
            #[cfg(any(exact_orientationlock, feature = "development"))]
            self.orientation.close();
        }
        if let Some(queue) = self.closed.as_mut() {
            if !queue() {
                return false;
            }
            self.closed = None;
        }
        true
    }

    fn take_revision(&mut self) -> Result<Option<Revision>, String> {
        self.take_revision_observing_edits(|_| {})
    }
}
