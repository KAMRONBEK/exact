//! A function that answers a resource more than once. It returns an async iterator, and the call
//! reads one value of it for each pull of the host.
use super::*;

/// The iterator that a function returned.
pub(super) struct Reader {
    iterator: usize,
    /// Whether it has given the value that the host asked for.
    holds: bool,
    last: Option<Vec<u8>>,
}

/// How far a call has come.
pub(super) enum Step {
    /// It waits for a module.
    Waits,
    Value(Vec<u8>),
    Reply(Vec<u8>),
}

impl LocalCall {
    /// Read the invocation's console even after the host has dropped a suspended reader.
    #[cfg(debug_assertions)]
    pub fn observe_console(&self) -> Option<impl Fn() -> Vec<String>> {
        let host = self.running.as_ref()?.engine.host_state.clone();
        Some(move || host.borrow().console_lines.clone())
    }

    /// The value that the call has now, and its number, which counts from one. The call goes on
    /// after [`Self::pull`]. When the iterator ends, the reply is its last value.
    pub fn take_value(&mut self) -> Option<(u64, Vec<u8>)> {
        let value = self.value.take()?;
        self.values += 1;
        Some((self.values, value))
    }

    /// Whether the host already took at least one value from this iterator.
    pub fn has_yielded(&self) -> bool {
        self.values != 0
    }

    /// Ask for the next value, once the host has shown the last one.
    pub fn pull(&mut self) {
        if self.running.is_none() {
            return;
        }
        self.resume(true, |_| {});
        while self.running.as_ref().is_some_and(|state| !state.holds()) {
            let Some((id, reply)) = self.late.pop_front() else {
                return;
            };
            // The function can have closed the stream that this value is for.
            let _ = self.complete_reply(id, reply);
        }
    }
}

impl Invocation {
    /// A generator queues return behind a pending next. Reject the outstanding module
    /// promises so it can leave an await, even when a catch then yields another value.
    /// Cleanup has one turn's budget and cannot start more provider work.
    pub(super) fn close_reader(&mut self) -> Result<(), RuntimeFault> {
        let root = self.reader.take().unwrap().iterator;
        let _bound = self
            .engine
            .turn_host
            .as_ref()
            .unwrap()
            .bind(self.host.clone());
        let deadline = self.engine.deadline();
        let vm = self.engine.pooled_vm.as_mut().unwrap();
        vm.set_deadline(deadline);
        let iterator = vm.root_at(root);
        let close = self.property(iterator, "return")?;
        let vm = self.engine.pooled_vm.as_mut().unwrap();
        if !is_callable(vm, close) {
            return Ok(());
        }
        let iterator = vm.root_at(root);
        let end = vm
            .call_value(close, iterator, &[])
            .map_err(|e| thrown(vm, e, &self.engine.config, |_| {}))?;
        vm.roots.handles[self.promise] = end;
        let pending: Vec<_> = self.host.borrow().pending.keys().copied().collect();
        let mut ids = pending.into_iter();
        loop {
            if let Some(id) = ids.next() {
                let failure = Host::unavailable("module-cancelled".into());
                let _ = self.host.borrow_mut().complete(id, Err(failure));
            }
            self.engine
                .pooled_vm
                .as_mut()
                .unwrap()
                .set_deadline(deadline);
            if self.pump(|_| {})?.is_some() || ids.len() == 0 {
                return Ok(());
            }
        }
    }

    /// Whether the call waits for [`LocalCall::pull`].
    pub(super) fn holds(&self) -> bool {
        self.reader.as_ref().is_some_and(|reader| reader.holds)
    }

    /// Follow the promise of the call to its answer, or to the next value of its iterator.
    pub(super) fn settle(
        &mut self,
        pull: bool,
        on_throw: impl FnOnce(&[ResolvedFrame]),
    ) -> Result<Step, RuntimeFault> {
        let engine = &mut self.engine;
        let _gate = engine.open_gate(self.target.as_deref(), &self.source, true);
        let _bound = engine.turn_host.as_ref().unwrap().bind(self.host.clone());
        let deadline = engine.deadline();
        engine.pooled_vm.as_mut().unwrap().set_deadline(deadline);
        if pull {
            self.next()?;
        }
        let mut on_throw = Some(on_throw);
        loop {
            let observe = on_throw.take();
            let settled = self.pump(|frames| {
                if let Some(observe) = observe {
                    observe(frames);
                }
            })?;
            let Some(settled) = settled else {
                return Ok(Step::Waits);
            };
            if self.reader.is_some() {
                return self.step(settled);
            }
            let iterates = self.iterates(settled)?;
            let vm = self.engine.pooled_vm.as_mut().unwrap();
            let settled = vm.root_at(self.promise);
            if !iterates {
                return self.answer(settled).map(Step::Reply);
            }
            self.reader = Some(Reader {
                iterator: vm.push_root(settled),
                holds: false,
                last: None,
            });
            self.next()?;
        }
    }

    fn encode(&mut self, value: JsValue) -> Result<Vec<u8>, ReplyDecodeErr> {
        let vm = self.engine.pooled_vm.as_mut().unwrap();
        let encoded = encode_js_reply_to_plan_bytes(
            vm,
            value,
            self.result.as_ref(),
            self.engine.config.memory_limit_bytes,
            #[cfg(debug_assertions)]
            None,
        );
        #[cfg(exact_skipped_lists)]
        if let Some(shape) = &self.result {
            exact_js_value::skipped::log(shape);
        }
        encoded
    }

    /// An answer of the wrong type goes to a host that reads streams as
    /// [`IbexAppCarrier::reply`] gives it.
    fn answer(&mut self, value: JsValue) -> Result<Vec<u8>, RuntimeFault> {
        match self.encode(value) {
            Err(ReplyDecodeErr::Shape(why)) if self.streams.is_some() => Ok(
                crate::carrier::refused_reply(self.result.as_ref(), why.to_string()),
            ),
            encoded => encoded.map_err(Host::encode_fault),
        }
    }

    fn property(&mut self, object: JsValue, name: &str) -> Result<JsValue, RuntimeFault> {
        let vm = self.engine.pooled_vm.as_mut().unwrap();
        let atom = vm.roots.atoms.intern(name);
        get_prop_result(vm, object, atom, None)
            .map_err(|e| thrown(vm, e, &self.engine.config, |_| {}))
    }

    fn iterates(&mut self, settled: JsValue) -> Result<bool, RuntimeFault> {
        // A getter can collect garbage.
        let vm = self.engine.pooled_vm.as_mut().unwrap();
        vm.roots.handles[self.promise] = settled;
        if self.streams.is_none() || !settled.is_object() {
            return Ok(false);
        }
        let next = self.property(settled, "next")?;
        Ok(is_callable(self.engine.pooled_vm.as_ref().unwrap(), next))
    }

    /// Ask the iterator for a value. Its promise takes the place of the call's.
    fn next(&mut self) -> Result<(), RuntimeFault> {
        let reader = self.reader.as_mut().ok_or_else(|| {
            RuntimeFault::runtime_error("the function answers once and has no next value")
        })?;
        reader.holds = false;
        let root = reader.iterator;
        let iterator = self.engine.pooled_vm.as_ref().unwrap().root_at(root);
        let next = self.property(iterator, "next")?;
        let vm = self.engine.pooled_vm.as_mut().unwrap();
        let iterator = vm.root_at(root);
        let step = vm
            .call_value(next, iterator, &[])
            .map_err(|e| thrown(vm, e, &self.engine.config, |_| {}))?;
        vm.roots.handles[self.promise] = step;
        Ok(())
    }

    fn step(&mut self, step: JsValue) -> Result<Step, RuntimeFault> {
        if !step.is_object() {
            return Err(RuntimeFault::runtime_error(
                "Iterator result is not an object",
            ));
        }
        let vm = self.engine.pooled_vm.as_mut().unwrap();
        vm.roots.handles[self.promise] = step;
        let done = self.property(step, "done")?;
        let vm = self.engine.pooled_vm.as_ref().unwrap();
        let step = vm.root_at(self.promise);
        if unsafe { ibex_vm::string::value_to_bool(vm.heap.cage_base(), done) } {
            let last = self.reader.as_mut().and_then(|reader| reader.last.take());
            return last
                .map(Step::Reply)
                .ok_or_else(|| RuntimeFault::runtime_error("Stream ended without a reply"));
        }
        let value = self.property(step, "value")?;
        let value = self.encode(value).map_err(Host::encode_fault)?;
        let reader = self.reader.as_mut().expect("the reader stepped");
        (reader.holds, reader.last) = (true, Some(value.clone()));
        Ok(Step::Value(value))
    }
}
