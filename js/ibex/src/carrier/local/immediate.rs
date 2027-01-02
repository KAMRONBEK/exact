//! Local calls whose provider answers at once, for the hostless runner.
use super::*;
use crate::carrier::{one_shot, refused_reply};
use crate::JsHttpTransport;
use exact_engine_api::Kind;

type Answer = dyn Fn(LocalRequest) -> Result<Vec<u8>, CallFailure>;

// Match every request as it arrives. The enclosing promise can settle before
// the next poll, so only delivery can wait for the pump.
struct Immediate {
    host: Rc<RefCell<Host>>,
    answer: Rc<Answer>,
    ready: std::collections::VecDeque<(u64, Result<Vec<u8>, CallFailure>)>,
}

impl TurnHost for Immediate {
    fn request(&mut self, op: &str, text: &str) -> Result<String, String> {
        let mut host = self.host.borrow_mut();
        if op == "poll" {
            if let Some((id, answer)) = self.ready.pop_front() {
                host.complete(id, answer)?;
            }
        }
        let reply = host.request(op, text)?;
        if let Some(request) = host.requests.pop() {
            self.ready.push_back((request.id, (self.answer)(request)));
        }
        Ok(reply)
    }

    fn arrays(&mut self) -> Option<&mut Arrays> {
        None
    }
}

impl IbexAppCarrier {
    fn invoke_immediate(
        &mut self,
        target: Option<&str>,
        source: &str,
        args: &[u8],
        answer: Rc<Answer>,
    ) -> Result<Vec<u8>, RuntimeFault> {
        let turn = crate::TurnCall {
            host: Rc::new(RefCell::new(Immediate {
                host: Host::open(self)?,
                answer,
                ready: Default::default(),
            })),
            pump: "__exactLocalPump".into(),
            entropy_seed: None,
        };
        let signature = self.local_signature(source, args)?.clone();
        let _bound = self
            .engine
            .turn_host
            .as_ref()
            .unwrap()
            .bind(turn.host.clone());
        self.engine.replace_retired_runtime();
        self.engine
            .exec_rooted(
                crate::ModuleRef::Carrier(&self.bytecode),
                source,
                crate::ArgsInput::ValidatedBytes(args),
                Some(&signature),
                |why| Ok(refused_reply(signature.result.as_ref(), why)),
                Some(&turn),
                target,
            )
            .map(|outcome| outcome.value_bytes)
    }
}

/// A carrier whose module operations are answered before the call returns. It belongs to the
/// thread that opened it.
pub struct HostlessCarrier {
    carrier: IbexAppCarrier,
    answers: Option<Rc<Answer>>,
}

impl HostlessCarrier {
    /// `http` serves `exact:http` under the grants and the operations the plan declares.
    /// `local` answers module operations, if the plan has any. `secrets` keeps the secrets the
    /// app's `exact:secrets` import names.
    pub fn open(
        plan_bytes: &[u8],
        ibc_bytes: Vec<u8>,
        http: std::sync::Arc<dyn JsHttpTransport>,
        local: Option<Box<Answer>>,
        secrets: Option<std::sync::Arc<dyn exact_service_secrets::SecretStore>>,
    ) -> Result<Self, String> {
        let mut carrier =
            IbexAppCarrier::from_bytes(plan_bytes, ibc_bytes, crate::EngineConfig::default())?
                .with_http_transport(http)?;
        if let Some(store) = secrets {
            carrier = carrier.with_secret_store(store)?;
        }
        if local.is_some() {
            carrier.engine = carrier.engine.with_turn_host();
        }
        let answers = local.map(Rc::from);
        Ok(Self { carrier, answers })
    }

    /// Select the authored test's date and zone before the first module evaluation.
    #[cfg(feature = "test-zone")]
    pub fn with_test_clock(mut self, clock: crate::TestClock) -> Self {
        self.carrier
            .engine
            .set_clock(crate::clock::Clock::Test(clock));
        self
    }

    /// Give `sink` each line that a function or the session actor writes to its console, also
    /// when the call then fails or never ends. The lines can hold kept secrets.
    #[cfg(feature = "test-zone")]
    pub fn with_test_console(self, sink: crate::ConsoleSink) -> Self {
        let host = &self.carrier.engine.host_state;
        host.borrow_mut().console_sink = Some(sink);
        self
    }

    /// Bind `exact:app` direct functions and `exact:table` shared tables from opened compiled
    /// libraries.
    #[cfg(feature = "direct")]
    pub fn with_direct_libraries(
        mut self,
        libraries: Vec<exact_library_carrier::Library>,
    ) -> Result<Self, String> {
        self.carrier = self.carrier.with_direct_libraries(libraries)?;
        Ok(self)
    }

    /// As [`IbexAppCarrier::with_local_streams`], for a call that
    /// [`IbexAppCarrier::start_local_answer`] starts.
    pub fn with_local_streams<'a>(
        mut self,
        compiled: impl Iterator<Item = &'a str>,
    ) -> Result<Self, String> {
        let allowed = Host::build_allowed(&self.carrier.plan, true, compiled)?;
        self.carrier = self.carrier.with_local_streams();
        self.carrier.local_allowed = std::cell::OnceCell::from(Rc::new(allowed));
        Ok(self)
    }

    /// The app a session actor starts its calls with.
    pub fn app(&self) -> &IbexAppCarrier {
        &self.carrier
    }

    /// As [`IbexAppCarrier::reply`].
    pub fn reply(&mut self, target: (&str, Kind), source: &str, args: &[u8]) -> Reply {
        let Some(answer) = &self.answers else {
            return self.carrier.reply(Some(target), source, args);
        };
        let target = one_shot(Some(target));
        let result = (self.carrier).invoke_immediate(target, source, args, answer.clone());
        Reply::Called(result.map_err(|fault| fault.to_call_failure(source)))
    }
}
