//! What a page of the web in an `iframe` tells the app (LLP 1271.009 D10).
use super::*;
use display::host::pages::Told;
use exact_plan::EventKind::{self, *};

/// What the app knows of the page, and what it waits for.
#[derive(Default)]
pub(super) struct Tale {
    last: RefCell<Place>,
    /// A page is on its way or still loads. Its end is one event.
    pub busy: Cell<bool>,
    /// It is a step through the history, which can end in the page that is there.
    pub step: Cell<bool>,
    /// The page that is there still loads.
    pub loading: Cell<bool>,
    /// An address of the app has not started yet, so the next start is no link.
    pub ours: Cell<bool>,
    /// How often the entries of the last source are going away.
    pub clearing: Cell<u32>,
    /// The browser shows a page of its own about an error.
    broken: Cell<bool>,
}

#[derive(Clone, Default, PartialEq)]
struct Place {
    url: String,
    title: String,
    back: bool,
    forward: bool,
}

impl Tale {
    pub fn steps(&self, sent: Result<()>) -> Result<()> {
        if sent.is_ok() {
            self.busy.set(true);
            self.step.set(true);
        }
        sent
    }

    pub fn cleared(&self) {
        self.clearing.set(self.clearing.get().saturating_sub(1));
    }

    /// The app has named another source.
    pub fn forget(&self) {
        self.end();
        self.broken.set(false);
        self.last.take();
    }

    pub fn end(&self) {
        self.busy.set(false);
        self.step.set(false);
        self.loading.set(false);
        self.ours.set(false);
    }
}

/// The address without its scheme, as the browser titles a page that has no title.
fn bare(text: &str) -> &str {
    text.split_once("://")
        .map_or(text, |(_, rest)| rest)
        .trim_end_matches('/')
}

impl Open {
    /// Whether the history of the source has a page before and after this one.
    pub(super) unsafe fn ways(&self, view: &ICoreWebView2) -> Result<(bool, bool)> {
        let (mut back, mut forward) = Default::default();
        view.CanGoBack(&mut back)?;
        view.CanGoForward(&mut forward)?;
        let ours = self.tale.clearing.get() == 0;
        Ok((ours && back.as_bool(), ours && forward.as_bool()))
    }

    unsafe fn here(&self, view: &ICoreWebView2) -> Result<Place> {
        if !self.web.get() {
            // The history of the web view has the documents before this one.
            return Ok(Place {
                url: "about:blank".into(),
                ..Place::default()
            });
        }
        if self.fresh.get() {
            // The page that is there belongs to the last source.
            return Ok(Place::default());
        }
        let (mut url, mut title) = (PWSTR::null(), PWSTR::null());
        view.Source(&mut url)?;
        let url = take_pwstr(url);
        view.DocumentTitle(&mut title)?;
        let mut title = take_pwstr(title);
        if self.tale.broken.get() || bare(&title) == bare(&url) {
            title.clear();
        }
        let (back, forward) = self.ways(view)?;
        Ok(Place {
            url,
            title,
            back,
            forward,
        })
    }

    unsafe fn tell(&self, event: EventKind, destination: String, why: (&'static str, String)) {
        self.tell_of(event, destination, why, None);
    }

    /// The same for a step that waits under a number.
    pub(super) unsafe fn tell_of(
        &self,
        event: EventKind,
        destination: String,
        why: (&'static str, String),
        step: Option<u64>,
    ) {
        let (document, listens) = {
            let shown = self.shown.borrow();
            (shown.document, shown.listens)
        };
        let Some(engine) = self.engine.upgrade().filter(|_| listens) else {
            return;
        };
        let here = self.view().map(|(_, view)| self.here(&view));
        let here = here.and_then(Result::ok).unwrap_or_else(|| Place {
            // A browser that has ended says nothing more, and its history has ended with it.
            back: false,
            forward: false,
            ..self.tale.last.take()
        });
        self.tale.last.replace(here);
        let Place {
            url,
            title,
            back,
            forward,
        } = self.tale.last.borrow().clone();
        let (error, message) = why;
        let told = Told {
            event,
            url,
            title,
            back,
            forward,
            loading: self.tale.loading.get(),
            destination,
            error,
            message,
        };
        #[cfg(feature = "copy-text")]
        let press = (told.pressed()).then(|| engine.targets.copies.lock().unwrap().interval());
        #[cfg(not(feature = "copy-text"))]
        let press = None;
        if let Some(message) = engine.targets.asked(document, press, told, step) {
            let _ = engine.tx.try_send(message);
        }
    }

    pub(super) unsafe fn fails(&self, error: &'static str, message: String) {
        self.tell(Navigateerror, String::new(), (error, message));
    }

    /// The title, the history or the place within the page can be another one.
    pub(super) unsafe fn changed(&self) {
        if self.fresh.get() || !self.shown.borrow().listens {
            return;
        }
        let here = self.view().map(|(_, view)| self.here(&view));
        if here.is_some_and(|here| here.is_ok_and(|here| here != *self.tale.last.borrow())) {
            self.tell(Currententrychange, String::new(), Default::default());
        }
    }

    /// A step that the document cannot take. Only a press can open a new window.
    pub(super) unsafe fn attempted(&self, uri: String, forms: Option<Forms>, pressed: bool) {
        if let Some(to) = forms.and_then(|f| f.navigation(uri, pressed, self.asks())) {
            self.tell(Navigate, to, Default::default());
        }
    }

    pub(super) fn asks(&self) -> bool {
        self.shown.borrow().asks
    }

    /// The `navigationType` of a step that the app decides about.
    pub(super) unsafe fn turns(
        &self,
        args: &ICoreWebView2NavigationStartingEventArgs,
        to: &str,
    ) -> Result<Option<&'static str>> {
        let (mut pressed, mut redirected) = Default::default();
        args.IsUserInitiated(&mut pressed)?;
        args.IsRedirected(&mut redirected)?;
        // An older runtime does not say what kind it is. The app then decides about a reload too.
        let mut kind = COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT;
        if let Ok(args) = args.cast::<ICoreWebView2NavigationStartingEventArgs3>() {
            args.NavigationKind(&mut kind)?;
        }
        let place = self.view().is_some_and(|(_, view)| within(&view, to));
        let app = self.tale.ours.get().then(|| self.address.borrow().clone());
        let app = app.map(|named| {
            named.unwrap_or_else(|| match &self.shown.borrow().content {
                Content::Web(first) => first.to_string(),
                _ => String::new(),
            })
        });
        let start = Start {
            to,
            app: app.as_deref(),
            stays: place || kind != COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT,
            redirected: redirected.as_bool(),
            pressed: pressed.as_bool(),
        };
        if start.ours() {
            self.tale.ours.set(false);
        }
        Ok(start.asks())
    }

    /// The page stays, and the app gets the address. One without a server has nothing to tell.
    pub(super) unsafe fn decides(&self, kind: &str, to: &str) {
        if to.starts_with("https://") || to.starts_with("http://") {
            self.tell(Navigate, format!("{kind}\n{to}"), Default::default());
        }
    }

    /// A page is on its way. A person can have asked for it with a link.
    pub(super) unsafe fn starts(
        &self,
        args: &ICoreWebView2NavigationStartingEventArgs,
        to: String,
    ) -> Result<()> {
        let (mut pressed, mut again) = Default::default();
        args.IsUserInitiated(&mut pressed)?;
        args.IsRedirected(&mut again)?;
        // An older runtime does not say what kind it is.
        let mut kind = COREWEBVIEW2_NAVIGATION_KIND_RELOAD;
        if let Ok(args) = args.cast::<ICoreWebView2NavigationStartingEventArgs3>() {
            args.NavigationKind(&mut kind)?;
        }
        let goes = kind == COREWEBVIEW2_NAVIGATION_KIND_NEW_DOCUMENT;
        let place = goes && self.view().is_some_and(|(_, view)| within(&view, &to));
        self.tale.busy.set(!place);
        let step = kind == COREWEBVIEW2_NAVIGATION_KIND_BACK_OR_FORWARD;
        self.tale.step.set(step);
        // WebView2 counts what the app asks for as a person's wish too.
        // An app that decides has heard of each step of the page before it starts.
        if again.as_bool() || self.asks() || self.tale.ours.take() {
            return Ok(());
        }
        if pressed.as_bool() && goes && !place {
            self.tell(Navigate, to, Default::default());
        }
        Ok(())
    }

    /// The page is there, and loads.
    pub(super) unsafe fn arrives(&self, args: &ICoreWebView2ContentLoadingEventArgs) -> Result<()> {
        let mut broken = Default::default();
        args.IsErrorPage(&mut broken)?;
        self.tale.broken.set(broken.as_bool());
        self.tale.busy.set(true);
        self.tale.step.set(false);
        self.tale.loading.set(true);
        self.holds.borrow_mut().arrives();
        self.tell(Currententrychange, String::new(), Default::default());
        Ok(())
    }

    /// The last page on its way has loaded, or it failed.
    pub(super) unsafe fn completes(
        &self,
        args: &ICoreWebView2NavigationCompletedEventArgs,
        whole: bool,
    ) -> Result<()> {
        let (mut status, mut reason) = (0, Default::default());
        args.WebErrorStatus(&mut reason)?;
        if let Ok(args) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
            args.HttpStatusCode(&mut status)?;
        }
        // The app has asked for another page since.
        let busy = !self.tale.ours.get() && self.tale.busy.take();
        self.tale.loading.set(false);
        if whole && status < 400 {
            // A place within a page is no other page.
            if !self.loaded.replace(true) {
                if let Some(engine) = self.engine.upgrade() {
                    engine.tell(Heard::Loaded(self.shown.borrow().document));
                }
                self.tell(Navigatesuccess, String::new(), Default::default());
            }
        } else if busy && reason != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED {
            self.fails("NetworkError", explain(status, reason));
        }
        Ok(())
    }

    /// Follow the title, the history and the place within the page.
    pub(super) unsafe fn watch(self: &Rc<Self>, view: &ICoreWebView2) -> Result<()> {
        let mut token = 0;
        let open = Rc::downgrade(self);
        let titles = DocumentTitleChangedEventHandler::create(Box::new(move |_, _| {
            open.upgrade().iter().for_each(|open| open.changed());
            Ok(())
        }));
        view.add_DocumentTitleChanged(&titles, &mut token)?;
        let open = Rc::downgrade(self);
        let history = HistoryChangedEventHandler::create(Box::new(move |_, _| {
            open.upgrade().iter().for_each(|open| open.changed());
            Ok(())
        }));
        view.add_HistoryChanged(&history, &mut token)?;
        let open = Rc::downgrade(self);
        let places = SourceChangedEventHandler::create(Box::new(move |_, args| {
            let (Some(open), Some(args)) = (open.upgrade(), args) else {
                return Ok(());
            };
            let mut page = Default::default();
            args.IsNewDocument(&mut page)?;
            // Another page says so when it is there.
            if !page.as_bool() {
                if open.tale.step.take() {
                    open.tale.busy.set(false);
                }
                open.changed();
            }
            Ok(())
        }));
        view.add_SourceChanged(&places, &mut token)
    }
}

/// Why a page did not load, for the person.
fn explain(status: i32, reason: COREWEBVIEW2_WEB_ERROR_STATUS) -> String {
    let why = match reason {
        _ if status >= 400 => return format!("HTTP {status}"),
        COREWEBVIEW2_WEB_ERROR_STATUS_HOST_NAME_NOT_RESOLVED => "no server has this name",
        COREWEBVIEW2_WEB_ERROR_STATUS_TIMEOUT => "the server did not answer in time",
        COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_COMMON_NAME_IS_INCORRECT
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_EXPIRED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CLIENT_CERTIFICATE_CONTAINS_ERRORS
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_REVOKED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CERTIFICATE_IS_INVALID => {
            "the certificate of the server is not valid"
        }
        COREWEBVIEW2_WEB_ERROR_STATUS_SERVER_UNREACHABLE
        | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_ABORTED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CONNECTION_RESET
        | COREWEBVIEW2_WEB_ERROR_STATUS_DISCONNECTED
        | COREWEBVIEW2_WEB_ERROR_STATUS_CANNOT_CONNECT => "no connection to the server",
        _ => "the page did not load",
    };
    why.into()
}
