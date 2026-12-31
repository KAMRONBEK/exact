//! The requests of a web page that wait for the action of the app (LLP 1271.009 D12).
use super::*;
use exact_plan::EventKind::Navigate;
use holds::{Paused, Step, Turn};

/// Call a DevTools method. The browser refuses one for a request that it has given up, which needs
/// no answer.
unsafe fn call(view: &ICoreWebView2, (method, params): (&str, String)) {
    let (method, params) = (HSTRING::from(method), HSTRING::from(params));
    let _ = view.CallDevToolsProtocolMethod(&method, &params, None);
}

impl Open {
    /// Turn on what lets a request wait, one method after the other, and then load the page.
    pub(super) unsafe fn hold_requests(
        self: &Rc<Self>,
        view: &ICoreWebView2,
        methods: &'static [(&'static str, &'static str)],
    ) -> Result<()> {
        if methods.len() == holds::START.len() {
            self.hear_requests(view)?;
        }
        let Some(((method, params), rest)) = methods.split_first() else {
            self.sent.set(None);
            return self.load();
        };
        let open = Rc::downgrade(self);
        let next =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |done, answer| {
                let open = open.upgrade();
                if let Some((open, (_, view))) =
                    open.and_then(|open| Some((open.clone(), open.view()?)))
                {
                    // Without one of them a step could go on by itself, so then no page loads.
                    let known = || *method != holds::TREE || open.holds.borrow_mut().knows(&answer);
                    let done = done.and_then(|()| known().then_some(()).ok_or(E_FAIL.into()));
                    open.prepared(done.and_then(|()| open.hold_requests(&view, rest)));
                }
                Ok(())
            }));
        view.CallDevToolsProtocolMethod(&HSTRING::from(*method), &HSTRING::from(*params), &next)
    }

    unsafe fn hear_requests(self: &Rc<Self>, view: &ICoreWebView2) -> Result<()> {
        let mut token = 0;
        let open = Rc::downgrade(self);
        let pauses = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, args| {
            let (Some(open), Some(args)) = (open.upgrade(), args) else {
                return Ok(());
            };
            let mut json = PWSTR::null();
            args.ParameterObjectAsJson(&mut json)?;
            match Paused::read(&take_pwstr(json)) {
                Some(paused) => open.paused(paused),
                None => Ok(()),
            }
        }));
        view.GetDevToolsProtocolEventReceiver(w!("Fetch.requestPaused"))?
            .add_DevToolsProtocolEventReceived(&pauses, &mut token)?;
        let open = Rc::downgrade(self);
        let rules = DevToolsProtocolEventReceivedEventHandler::create(Box::new(move |_, _| {
            let open = open.upgrade();
            open.inspect(|open| open.holds.borrow_mut().preloads());
            Ok(())
        }));
        view.GetDevToolsProtocolEventReceiver(w!("Preload.ruleSetUpdated"))?
            .add_DevToolsProtocolEventReceived(&rules, &mut token)
    }

    /// A step of the page starts. `kind` is none if the app needs no answer. Whether the step goes on
    /// until its request pauses. If it does not, the app hears of it here.
    pub(super) unsafe fn pauses(
        &self,
        args: &ICoreWebView2NavigationStartingEventArgs,
        kind: Option<&'static str>,
        to: &str,
        navigation: u64,
    ) -> Result<bool> {
        if kind.is_none() && self.view().is_some_and(|(_, view)| within(&view, to)) {
            self.holds.borrow_mut().starts_here();
            return Ok(true);
        }
        self.drops();
        let step = kind.map(|kind| Step {
            kind,
            to: to.into(),
            navigation,
        });
        // Only a request with a body names its type.
        let mut posts = Default::default();
        args.RequestHeaders()?
            .Contains(w!("Content-Type"), &mut posts)?;
        let pauses = self.holds.borrow_mut().starts(step, posts.as_bool());
        if let Some(kind) = kind.filter(|_| !pauses) {
            self.refuses(kind, to.into());
        }
        Ok(pauses)
    }

    /// Ask the app about a step that is refused already. If the action lets it, it starts anew.
    pub(super) unsafe fn refuses(&self, kind: &'static str, to: String) {
        let web = to.starts_with("https://") || to.starts_with("http://");
        if web {
            let navigation = 0;
            let step = Step {
                kind,
                to,
                navigation,
            };
            self.hold(step, None);
        }
    }

    unsafe fn hold(&self, step: Step, request: Option<String>) {
        self.drops();
        let to = format!("{}\n{}", step.kind, step.to);
        let number = self.holds.borrow_mut().hold(step, request);
        self.tell_of(Navigate, to, Default::default(), Some(number));
    }

    /// A request waits in the browser.
    unsafe fn paused(&self, paused: Paused) -> Result<()> {
        let Some((_, view)) = self.view() else {
            return Ok(());
        };
        let turn = self.holds.borrow_mut().paused(&paused);
        match turn {
            Turn::Goes => call(&view, Paused::goes(&paused.request)),
            Turn::Stops => call(&view, Paused::stops(&paused.request)),
            Turn::Asks(step) => self.hold(step, Some(paused.request)),
            Turn::Waits => (),
        }
        Ok(())
    }

    /// The step that waits comes to nothing.
    pub(super) unsafe fn drops(&self) {
        let request = self.holds.borrow_mut().drops();
        if let (Some(request), Some((_, view))) = (request, self.view()) {
            call(&view, Paused::stops(&request));
        }
    }

    /// The action has run for the step with this number.
    pub(super) unsafe fn answers(self: &Rc<Self>, number: u64, goes: bool) -> Result<()> {
        let held = self.holds.borrow_mut().answered(number, goes);
        let (Some(held), Some((_, view))) = (held, self.view()) else {
            return Ok(());
        };
        match held.request {
            Some(request) if goes => {
                self.navigation.set(Some(held.step.navigation));
                self.tale.busy.set(true);
                self.tale.step.set(false);
                call(&view, Paused::goes(&request));
                Ok(())
            }
            Some(request) => {
                call(&view, Paused::stops(&request));
                Ok(())
            }
            None if goes => self.navigate(&held.step.to),
            None => Ok(()),
        }
    }
}
