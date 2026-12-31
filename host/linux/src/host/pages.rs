//! The documents of each `iframe`, for a window that shows them in web views (LLP 1271.009).
pub use super::asks::{Ask, Forms, Told};
use super::Host;
use crate::{keys::parse_chord, Calls, Http, Rect};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use exact_core_plan::{frame_veto, node_bindings, vocab::PropId, BindingKey, FRAME_EVENTS};
use exact_plan::NodesId;
use exact_scene::{Kind, Target};
use std::{collections::HashMap, sync::Arc};

/// The page moved the focus to an `iframe`, and its document gets the keyboard.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Entry {
    /// Another number each time.
    pub turn: u32,
    pub at: At,
}

/// Where the keyboard enters a document.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum At {
    /// Where it was the last time.
    #[default]
    Last,
    /// Tab enters at the start, and with Shift at the end.
    Start,
    End,
}

/// What one `iframe` shows in the applied revision.
#[derive(Clone, Debug, PartialEq)]
pub struct Page {
    pub session: u64,
    pub target: Target,
    /// The number of its declaration. A bundled document is known by it.
    pub declaration: u32,
    pub source: Arc<str>,
    /// Its `sandbox` allows scripts. The check then asks a document of the app for a `message`
    /// handler.
    pub scripts: bool,
    /// The app listens to what a page of the web does, or takes the links of a document.
    pub listens: bool,
}

impl Page {
    /// Whether both show one document in one place. Another element can advance the revision.
    pub fn same(&self, other: &Self) -> bool {
        let place = |p: &Self| (p.session, p.target.node, p.target.generation, p.declaration);
        place(self) == place(other) && self.source == other.source
    }

    /// The document with the policy of its `sandbox`: it uses only what it contains, and
    /// without scripts it runs nothing. `first` comes before it.
    pub fn html(&self, bundled: &HashMap<u32, Arc<str>>, first: &str) -> Option<String> {
        const POLICY: &str = "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; form-action 'none'; base-uri 'none'";
        let scripts = match self.scripts {
            true => "; script-src 'unsafe-inline'",
            false => "",
        };
        let given;
        let body = match bundled.get(&self.declaration) {
            Some(body) => &**body,
            None => {
                given = inline(&self.source)?;
                &given
            }
        };
        // Standards mode keeps the body's height independent of the viewport.
        (!body.contains('\0')).then(|| {
            format!(
                r#"<!doctype html><meta http-equiv="Content-Security-Policy" content="{POLICY}{scripts}">{first}{body}"#
            )
        })
    }
}

/// The document in a `data:text/html` address.
fn inline(url: &str) -> Option<String> {
    let (header, payload) = url.split_once(',')?;
    let header = header.to_ascii_lowercase();
    let mime = header.strip_suffix(";base64").unwrap_or(&header);
    if !matches!(mime, "data:text/html" | "data:text/html;charset=utf-8") {
        return None;
    }
    let mut parts = payload.split('%');
    let mut bytes = parts.next()?.as_bytes().to_vec();
    for part in parts {
        let (code, rest) = part.split_at_checked(2)?;
        let digits = code.bytes().all(|b| b.is_ascii_hexdigit());
        bytes.push(u8::from_str_radix(code, 16).ok().filter(|_| digits)?);
        bytes.extend_from_slice(rest.as_bytes());
    }
    if header != mime {
        bytes = STANDARD.decode(bytes).ok()?;
    }
    String::from_utf8(bytes).ok()
}

impl<
        C: Calls,
        H: Http,
        const DATA: bool,
        const EDITS: bool,
        const ROUTES: bool,
        const SELECT: u32,
    > Host<C, H, DATA, EDITS, ROUTES, SELECT>
{
    /// Another value after every turn that can have changed an `iframe`. A new source
    /// alone publishes no revision of the scene.
    pub fn pages_turn(&self) -> (u64, u64, u64) {
        let header = &self.snapshot.header;
        (
            header.session,
            header.revision,
            exact_engine_api::Engine::next_turn_index(&self.engine),
        )
    }

    /// Every mounted `iframe` in reading order. One without a page waits for the
    /// engine's next revision.
    pub fn mounted_pages(&self) -> Vec<(u32, Option<Page>)> {
        let session = self.snapshot.header.session;
        let mut nodes = self.snapshot.all_reading_order();
        nodes.retain(|&id| {
            let item = self.snapshot.item(id);
            item.is_some_and(|i| Kind::of(i.node.kind) == Some(Kind::WebView))
        });
        let plan = self.engine.plan();
        let page = |node| {
            let (target, declaration, source) = self.engine.webview_grant(node)?;
            let node = plan.node(NodesId(declaration - 1));
            let sandbox = node_bindings(plan, &node).find(|b| b.is_prop(PropId::Sandbox));
            let mut events = node.handlers.iter().map(|id| plan.handler(id).event);
            Some(Page {
                listens: events.any(|e| FRAME_EVENTS[1..].contains(&e)),
                scripts: sandbox.and_then(|b| b.direct_text(plan)) == Some("allow-scripts"),
                session,
                target,
                declaration,
                source,
            })
        };
        nodes.into_iter().map(|node| (node, page(node))).collect()
    }

    /// Whether the source is a web page, whether the app hears every navigation, and whether a step
    /// of a web page waits for the action. The declaration alone decides these, so the window asks
    /// once when it opens the page.
    pub fn page_policy(&self, page: &Page) -> (bool, bool, bool) {
        let plan = self.engine.plan();
        let node = plan.node(NodesId(page.declaration - 1));
        let web = exact_core_link::reader::web_page(plan, &node);
        if web {
            let veto = frame_veto(plan, node);
            (web, veto != Some(false), veto.is_none())
        } else {
            let all = exact_core_link::reader::reports_all(plan, &node);
            (web, all, false)
        }
    }

    /// Add each `iframe` shown to the stops of the page.
    pub(super) fn with_pages(&self, mut stops: Vec<(u32, Rect)>) -> Vec<(u32, Rect)> {
        let pages = self.presented().map_or(&[][..], |shown| &shown.pages);
        // A page behind a dialog has no box.
        let open = pages
            .iter()
            .filter(|page| !page.rect.is_empty() && !self.inert(page.node))
            .filter(|page| self.tab_index(page.node).is_none_or(|index| index >= 0));
        stops.extend(open.map(|page| (page.node, page.rect)));
        stops
    }

    /// Whether `node` is an `iframe` whose border leaves its document no room.
    pub(super) fn no_room(&self, node: u32) -> bool {
        let Some(item) = self.snapshot.item(node) else {
            return false;
        };
        let paint = self.snapshot.row::<exact_scene::Paint>(node);
        let edges = paint.map_or([0.; 4], |(p, _)| [p.top, p.right, p.bottom, p.left]);
        let rect = Rect::snap(0., 0., item.node.width, item.node.height);
        Kind::of(item.node.kind) == Some(Kind::WebView)
            && rect.inset(edges.map(crate::frame::pixel)).is_empty()
    }

    /// The page has moved the focus. A document that has it now gets the keyboard.
    pub(super) fn focus_moved(&mut self, at: At) {
        if self.focus.and_then(|node| self.kind(node)) == Some(Kind::WebView) {
            let turn = self.entry.turn + 1;
            self.entry = Entry { turn, at };
        }
    }

    /// How the keyboard came to an `iframe` that has the focus.
    pub fn page_entry(&self, node: u32) -> Option<Entry> {
        (self.focus == Some(node)).then_some(self.entry)
    }

    /// The document in an `iframe` has the keyboard, as after a click.
    pub fn enter_page(&mut self, node: u32) {
        #[cfg(feature = "focus-groups")]
        self.leave_stop();
        self.stale |= self.focus != Some(node);
        self.focus = Some(node);
    }

    /// Tab went past the end of the document in an `iframe`, or past its start. When nothing
    /// else on the page takes the focus, the next Tab enters the document again.
    pub fn leave_page(&mut self, node: u32, back: bool) -> Result<(), String> {
        if self.focus != Some(node) {
            return Ok(());
        }
        let entry = self.entry;
        self.tab(back);
        if self.focus == Some(node) {
            self.entry = entry;
        }
        self.settle()
    }

    /// The `aria-keyshortcuts` of the shown buttons that work while a document has the
    /// keyboard. The keys that type and those that edit a text, with or without Shift, stay
    /// with the document.
    pub fn page_chords(&self) -> Vec<String> {
        let shown = self
            .presented()
            .map_or(&[][..], |painted| &painted.controls);
        let nodes = shown.iter().filter(|control| self.button(control.node));
        let metas = nodes.filter_map(|control| self.companion.nodes.get(&control.node));
        let chords = metas.filter_map(|meta| meta.aria_keyshortcuts.as_deref());
        let taken = |chord: &&str| {
            parse_chord(chord).is_some_and(|(key, held)| {
                let edits = key.len() == 1 && "acvxyz".contains(&key.to_ascii_lowercase());
                let plain = !(held.alt || held.meta);
                let function = key.len() > 1 && key.starts_with('F');
                (held.control || held.meta || function) && !(edits && plain)
            })
        };
        let chords = chords.flat_map(str::split_ascii_whitespace);
        chords.filter(taken).map(str::to_owned).collect()
    }

    /// A web page has loaded. Its box keeps the size that the app gave it.
    pub fn page_loaded(&mut self, page: &Page) -> Result<(), String> {
        let (session, target, declaration) = (page.session, page.target, page.declaration);
        let engine = &mut self.engine;
        engine.webview_loaded(session, target, declaration, &page.source)?;
        self.settle()
    }

    /// A web page did something that the app can listen to. Returns whether a step that waits for the
    /// action may go on.
    pub fn page_told(&mut self, page: &Page, told: &Told) -> Result<bool, String> {
        let from = (page.session, page.target, page.declaration, &*page.source);
        let goes = told.report(&mut self.engine, from)?;
        self.settle_from(told.pressed())?;
        Ok(goes)
    }

    /// A shown document sent the app a text, or none when it has ended its messages.
    pub fn page_said(&mut self, page: &Page, text: Option<&str>) -> Result<(), String> {
        let (session, target, declaration) = (page.session, page.target, page.declaration);
        let (engine, source) = (&mut self.engine, &*page.source);
        match text {
            Some(text) => engine.webview_message(session, target, declaration, source, text)?,
            None => engine.webview_closed(session, target, declaration, source)?,
        }
        self.settle()
    }

    /// Give the engine the height of a shown document at the width of its frame. The
    /// first height of a document also runs `load=`. Returns whether the size still applies.
    pub fn measure_page(
        &mut self,
        page: &Page,
        (width, height): (f32, f32),
        first: bool,
    ) -> Result<bool, String> {
        let (session, target, declaration) = (page.session, page.target, page.declaration);
        let source = &*page.source;
        let engine = &mut self.engine;
        let applies =
            engine.webview_size_for_source(session, target, declaration, source, width, height);
        if applies {
            if first {
                engine.webview_loaded(session, target, declaration, source)?;
            }
            self.settle()?;
        }
        Ok(applies)
    }
}
