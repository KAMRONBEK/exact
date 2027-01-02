#[cfg(feature = "queries")]
use super::live;
#[cfg(feature = "wall-clock")]
use super::services;
use super::{interactions, opens_browser, App, Interactions, Payload, Plan, Provider};
use exact_core_plan::lists;
use std::collections::BTreeMap;

pub const HIDE_REPAIR: &str = "To hide the window, put -exact-menu=\"status\" on a button, so that the person can bring it back.";

pub const DROP_REPAIR: &str = "On Linux, `dropAccept` is one type of your app, such as `x-exact/card`, or a list of file types, such as `image/*, .csv`. A list cannot name a type of your app, `text/plain` or `text/uri-list`. Give a drag source in the same app the type that you name.";

/// These windows take only the commands of their game or their activities.
pub(super) fn refuse_close(plan: &Plan) -> Result<(), String> {
    if exact_core_link::plan_closes_window(plan) {
        return Err("A Linux game and a Linux app with live activities cannot close their window from an action. Remove `close()` from this entry. The person closes the window with its close button.".into());
    }
    Ok(())
}

pub(super) const GAME_KEYS_REFUSAL: &str = "A Linux game sends its keys to the game and none to its page. Remove `keydown`, `keyup` and `keycapture` from its Linux entry.";

pub(super) const DRAWING_KEYS_REFUSAL: &str = "A Linux app with a Rust drawing sends `keydown` only to the focused text field, and sends no `keyup` or `keycapture`. Put `keydown` on the field itself, and remove `keyup` and `keycapture` from its Linux entry.";

pub(super) const TURN_REFUSAL: &str = "A Linux app with `host.linux.drawing` does not hear how the display is turned. Remove `orientationType` or `orientationAngle` from its Linux entry.";

pub(super) const BEFORE_UNLOAD_REFUSAL: &str = "This Linux window does not send `beforeunload`. An app has none with a collection, an account, reminders, live activities, live updates, server regions or a game. Remove the handler from its Linux entry.";

pub(super) const POINTER_REFUSAL: &str = "This Linux window sends no pointer events. An app has none with a Rust drawing, live activities, signed updates without `dataActor` or compiled app code, server regions or a game. Remove `pointerdowncapture`, `pointerdown`, `pointermove`, `pointerup` and `pointercancel` from its Linux entry, and `e: PointerEvent` from an action of `hover`. Use `press` for a tap.";

/// Whether an app hears a pointer event, or takes its record on `hover`.
pub(super) fn takes_pointers(plan: &Plan) -> bool {
    exact_core_plan::pointer_events(plan) || plan.handlers.iter().any(|h| plan.hover_pointer(h))
}

/// Whether an element handles a pointer event.
pub(super) fn hears_pointer(plan: &Plan, node: &exact_plan::NodesRow) -> bool {
    use exact_plan::EventKind::{
        Pointercancel, Pointerdown, Pointerdowncapture, Pointermove, Pointerup,
    };
    let mut events = node.handlers.iter().map(|id| plan.handler(id).event);
    events.any(|e| {
        matches!(
            e,
            Pointerdown | Pointerdowncapture | Pointermove | Pointerup | Pointercancel
        )
    })
}

pub(super) const SELECTION_REFUSAL: &str = "This Linux window reports no selection and cannot clear one. An app cannot do either with a Rust drawing, live activities, signed updates without `dataActor` or compiled app code, server regions or a game. Remove `selectionchange` and `removeAllRanges` from its Linux entry. The person can still select and copy the text.";

/// Whether an action hears what is selected in a paragraph, or clears it.
pub(super) fn text_selection(plan: &Plan) -> bool {
    let mut handlers = plan.handlers.iter();
    handlers.any(|h| h.event == exact_plan::EventKind::Selectionchange)
        || exact_core_plan::any_command(plan, |name, _| name == "removeAllRanges")
}

pub(super) const DECORATIONS_REFUSAL: &str = "This Linux window does not draw `decorations`. An app has none with server regions or a game. Remove `decorations` from its Linux entry.";

/// Ends the protocol of a presenter that draws `decorations`.
pub const DECORATIONS: &str = "+decorations";

pub const DECORATIONS_REPAIR: &str = "This presenter was built without `decorations`. Install it again with the `field-decorations` Cargo feature.";

pub(super) const STATUS_REFUSAL: &str = "This Linux window has no status item. An app has none with a Rust drawing, live activities, signed updates without `dataActor` or compiled app code, server regions or a game. Remove -exact-menu=\"status\" from its Linux entry.";

/// Ends the protocol of a presenter that links status items.
pub const TRAY: &str = "+tray";

pub(super) const ANSWERS_REFUSAL: &str = "A Linux window that shows a collection cannot say what a field has selected or where it draws its text. Remove `then=` from `setSelectionRange`, and `rangeFrame`, in this entry.";

pub const OPEN_REPAIR: &str = "This Linux window cannot run `openURL`. Where it takes links, put the address in `href`, which opens in the browser.";

pub const OPEN_REPLY_REPAIR: &str = "Linux cannot report the result of `openURL(url, id)`. Use `openURL(url)` to open the address without a reply.";

/// Ends the protocol of a presenter that runs `openURL`.
pub const LINKS: &str = "+links";

pub const LINKS_REPAIR: &str =
    "This presenter was built without `openURL`. Install it again with the `web-links` Cargo feature.";

pub const TRAY_REPAIR: &str = "This presenter was built without status items. Install it again with the `tray` Cargo feature.";

/// Ends the protocol of a presenter that links the pages of an `iframe`.
pub const READER: &str = "+reader";

pub const READER_REPAIR: &str =
    "This presenter was built without `iframe`. Install it again with the `reader` Cargo feature.";

/// Ends the protocol of a presenter that links the clock of a window with requests or sample rows.
pub const CLOCK: &str = "+clock";

pub const CLOCK_REPAIR: &str = "This presenter was built without translations, `exactTime()` and countdowns. Install it again with the `wall-clock` Cargo feature.";

/// Ends the protocol of a presenter that reads how the display is turned.
pub const ORIENTATION: &str = "+orientation";

pub const ORIENTATION_REPAIR: &str = "This presenter was built without `orientationType` and `orientationAngle`. Install it again with the `orientation` Cargo feature.";

/// Ends the protocol of a presenter that links pull to refresh.
pub const REFRESH: &str = "+refresh";

pub const REFRESH_REPAIR: &str = "This presenter was built without `refresh` and `refreshing`. Install it again with the `gtk-refresh` Cargo feature.";

/// Ends the protocol of a presenter that links context menus.
pub const CONTEXT: &str = "+context";

pub const CONTEXT_REPAIR: &str = "This presenter was built without context menus and popover panels. Install it again with the `context-menus` Cargo feature.";

/// Ends the protocol of a presenter that keeps the client of `dataActor` beside signed updates or
/// a document store.
pub const CLIENT: &str = "+client";

pub const CLIENT_REPAIR: &str = "This presenter was built without the client of `dataActor`. Install it again with the `script-actor` Cargo feature.";

impl App {
    /// An error if `dataActor` needs a client and the presenter has none `_linked`.
    pub fn check_client(&self, _linked: bool) -> Result<(), String> {
        #[cfg(feature = "data-actor")]
        if !_linked && !self.data_actor.is_empty() {
            return Err(CLIENT_REPAIR.into());
        }
        Ok(())
    }
}

/// Ends the protocol of a presenter that drags beside live queries or the client of `dataActor`.
pub const TRANSFERS: &str = "+transfers";

pub const TRANSFERS_REPAIR: &str = "This presenter was built without drag and drop. Install it again with the `transfers` Cargo feature.";

/// Ends the protocol of a presenter that opens and closes popovers from actions.
pub const POPOVERS: &str = "+popovers";

pub const POPOVERS_REPAIR: &str = "This presenter was built without `showPopover`, `hidePopover`, `togglePopover`, `toggle` and a `popovertargetaction` other than `\"hide\"`. Install it again with the `popover-commands` Cargo feature.";

/// Ends the protocol of a presenter whose windows share a collection.
pub const COLLECTION_WINDOWS: &str = "+windows";

pub const COLLECTION_WINDOWS_REPAIR: &str = "This presenter was built without support for multiple windows over a collection. Install it again with the `collection-windows` Cargo feature.";

/// Ends the protocol of a presenter that links the pane of an `aside`.
pub const SIDEBAR: &str = "+sidebar";

pub const SIDEBAR_REPAIR: &str = "This presenter was built without the sidebar of `aside toolbarPlacement=\"sidebar\"`. Install it again with the `custom-sidebar` Cargo feature.";

/// Ends the protocol of a presenter that links the store of `pictureCache` (LLP 1162.003 D3).
pub const PICTURES: &str = "+pictures";

pub const PICTURES_REPAIR: &str = "This presenter was built without `pictureCache`. Install it again with the `picture-cache` Cargo feature.";

#[cfg(feature = "picture-cache")]
pub(super) const PICTURES_REFUSAL: &str = "This Linux window keeps no pictures. An app keeps none with sample rows, a collection or app.ts without `auth`, compiled app code, native modules, the clipboard, live activities, build facts, signed updates, server regions or a game. Leave one of them out on Linux, or remove host.linux.pictureCache.";

/// Whether the app keeps pictures of its sources between launches.
pub fn keeps_pictures(app: &App) -> bool {
    #[cfg(feature = "picture-cache")]
    return app.images.cache.is_some();
    #[cfg(not(feature = "picture-cache"))]
    {
        let _ = app;
        false
    }
}

/// Whether the app's window gives an `aside` a pane of its own. The window of a collection, an
/// account, a drawing, a game or signed updates draws the `aside` in the page.
pub fn sidebar(app: &App, plan: &Plan) -> bool {
    let paned = match app.provider(plan).base() {
        #[cfg(feature = "account")]
        Provider::Account => false,
        #[cfg(feature = "drawing-activities")]
        Provider::DrawingActivities => false,
        #[cfg(feature = "signed-live")]
        Provider::Live => false,
        #[cfg(feature = "providers")]
        Provider::Providers => {
            matches!(&app.payload, Some(Payload::Providers(data)) if data.collection.is_none())
        }
        Provider::Origin | Provider::World(_) => false,
        _ => true,
    };
    paned && exact_core_link::plan_uses_custom_sidebar(plan)
}

/// Whether context menus and panels are an optional part of the app's presenter.
pub fn context_part(app: &App, plan: &Plan) -> bool {
    app.provider(plan).queries() && context_presenter(plan)
}

/// A window that draws no `decorations` has already refused an app with them.
#[cfg(feature = "field-decorations")]
pub(super) fn decorations(p: &Plan) -> Result<(), super::Refusals> {
    use super::AdmissionSite;
    use exact_core_plan::AdmissionHost::Gtk;
    if !exact_core_plan::field_decorations(p) {
        return Ok(());
    }
    let mut refusals = super::Refusals::default();
    for (i, n) in p.nodes.iter().enumerate() {
        let site = AdmissionSite::Node(exact_plan::NodesId(i as u32));
        refusals.check(site, exact_core_link::check_node_decorations(p, &n, Gtk));
    }
    refusals.finish()
}

impl App {
    /// Whether the app has `decorations` in a window that draws them without needing the commands.
    pub fn draws_ranges(&self, plan: &Plan) -> bool {
        let alone = match self.provider(plan) {
            Provider::Regions | Provider::World(_) => false,
            _ if self.updated_ranges => true,
            #[cfg(feature = "signed-live")]
            Provider::Live => true,
            #[cfg(feature = "activity-queries")]
            provider => provider.has_activities(),
            #[cfg(all(feature = "activities", not(feature = "activity-queries")))]
            Provider::Activities => true,
            #[cfg(not(feature = "activity-queries"))]
            _ => false,
        };
        alone && exact_core_plan::field_decorations(plan)
    }

    fn uses(&self, plan: &Plan) -> Interactions {
        match self.updated_ranges {
            true => super::window::beside_decorations(plan, false),
            false => interactions(plan, false),
        }
    }
}

/// Whether the clock is a part of the app's presenter. Without requests and sample rows, the
/// clock has a presenter of its own.
pub fn clock(app: &App, plan: &Plan) -> bool {
    #[cfg(feature = "providers")]
    if let Some(Payload::Providers(data)) = &app.payload {
        return data.collection.is_none()
            && data.module.is_none()
            && super::origin::reads_time(plan);
    }
    app.payload.is_none()
        && app.regions.is_none()
        && (app.binding.is_some() || !plan.fetches.is_empty())
        && super::origin::needs_clock(plan)
}

pub fn unsupported(missing: &BTreeMap<String, usize>) -> String {
    let names = missing
        .keys()
        .map(String::as_str)
        .collect::<Vec<_>>()
        .join(", ");
    let mut advice = format!("Remove {names} from the Linux entry");
    lists::repair::<{ u32::MAX }>(missing, &mut advice);
    for hint in missing.keys().filter_map(|key| match key.as_str() {
        "handlers.event.compositionend" => Some("Use submit instead."),
        "command.hideWindow" => Some(HIDE_REPAIR),
        "command.openURL" => Some(OPEN_REPAIR),
        "command.openURL.reply" => Some(OPEN_REPLY_REPAIR),
        "value.prop.dropAccept" => Some(DROP_REPAIR),
        super::videos::CONTROLS => Some(super::videos::CONTROLS_REPAIR),
        _ => None,
    }) {
        advice.push_str(". ");
        advice.push_str(hint.trim_end_matches('.'));
    }
    format!("{advice}.")
}

pub(super) fn shows_picker(plan: &Plan) -> bool {
    exact_core_plan::any_command(plan, |name, _| name == "showPicker")
}

/// Whether an action hears from the window's own editors.
pub(super) fn editor_answers(plan: &Plan) -> bool {
    exact_core_plan::uses_range_frame(plan)
        || exact_core_plan::any_command(plan, |name, _| {
            name.starts_with(exact_plan::SELECTION_THEN)
        })
}

/// Whether an action commands an editor of the window.
pub(super) fn editor_commands(plan: &Plan) -> bool {
    exact_core_plan::uses_range_frame(plan)
        || exact_core_plan::any_command(plan, |name, _| {
            exact_core_plan::text_method(name).is_some()
        })
}

pub(super) fn check_geometry(plan: &Plan) -> Result<(), String> {
    if list_geometry(plan) {
        Ok(())
    } else {
        Err("Linux supplies only `scroll.visibleKeys` in `exactGeometry`. Remove other fields from the geometry shape.".into())
    }
}

/// Linux can answer a geometry request from the measured rows alone.
pub(super) fn list_geometry(plan: &Plan) -> bool {
    plan.resources
        .iter()
        .filter(|r| plan.str(r.source) == "exactGeometry")
        .all(|row| {
            plan.type_(row.ty).fields.len == 1
                && exact_core_plan::visible_rows(plan, &row).is_some()
        })
}

/// Whether the window itself supplies each source, with those of its canvases where `surfaces` draw
/// them.
pub(super) fn viewport_only(plan: &Plan, surfaces: bool) -> bool {
    let mut names = plan.sources.iter().map(|s| plan.str(s.name));
    plan.fetches.is_empty()
        && names.all(|name| name == "exactViewport" || surfaces && super::surfaces::answers(name))
}

pub(super) fn package_protocol(app: &App, plan: &Plan) -> String {
    let provider = app.provider(plan);
    let mut protocol = provider.protocol();
    if provider.collection() && super::origin::field_actions(plan) {
        protocol.push_str("-fields");
    }
    if provider != Provider::Plain && editor_commands(plan) {
        protocol.push_str("-editor");
    }
    if editor_answers(plan) {
        protocol.push_str("-answers");
    }
    if reads_formats(plan) {
        protocol.push_str("-formats");
    }
    if opens_browser(plan) {
        protocol.push_str("-links");
    }
    if links_windows(plan) {
        protocol.push_str("-windows");
    }
    if super::remote::asks_by_post(plan) {
        protocol.push_str("-posts");
    }
    if plan.has_pictures() {
        protocol.push_str("-pictures");
    }
    if context_menus(plan) {
        protocol.push_str("-context");
        // An older presenter would run the action without its `PointerEvent`.
        if plan.takes_event_record(exact_plan::EventKind::Contextmenu, 0) {
            protocol.push_str("-record");
        }
    }
    if super::panels(plan) {
        protocol.push_str("-panels");
    }
    if popover_actions(plan) {
        protocol.push_str("-popovers");
    }
    if super::motion::used(plan) {
        protocol.push_str("-moves");
    }
    if takes_pointers(plan) {
        protocol.push_str("-pointers");
    }
    if text_selection(plan) {
        protocol.push_str("-selection");
    }
    if shows_picker(plan) {
        protocol.push_str("-picker");
    }
    if exact_core_plan::uses_motion_results(plan) {
        protocol.push_str("-ends");
    }
    if clock(app, plan) {
        protocol.push_str("-clock");
    }
    // A presenter can predate either, and its page would then go anywhere at its site.
    for (mark, veto) in [("-decides", Some(true)), ("-waits", None)] {
        if super::frames::answers(plan, veto) {
            protocol.push_str(mark);
        }
    }
    if plan
        .nodes
        .iter()
        .any(|node| exact_core_link::reader::reports_all(plan, &node))
    {
        protocol.push_str("-automatic");
    }
    protocol
}

/// Whether an action hears the formats at the selection of a Markdown field.
pub fn reads_formats(plan: &Plan) -> bool {
    let mut handlers = plan.handlers.iter();
    handlers.any(|h| h.event == exact_plan::EventKind::Select)
}

/// Whether the presenter that an app builds for its modules, the clipboard or reminders links the
/// window's commands and facts. One with a collection has rules of its own.
pub fn module_commands(app: &App, plan: &Plan) -> bool {
    #[cfg(feature = "providers")]
    if let Some(Payload::Providers(data)) = &app.payload {
        return data.collection.is_none() && window_commands(plan);
    }
    let _ = (app, plan);
    false
}

#[cfg(feature = "providers")]
pub(super) fn window_commands(plan: &Plan) -> bool {
    let mut sources = plan.sources.iter().map(|s| plan.str(s.name));
    opens_windows(plan)
        || interactions(plan, false).collection_commands
        || exact_core_plan::native_tables::plan_uses_transfers(plan)
        || opens_browser(plan)
        || sources.any(|name| matches!(name, "exactPage" | "exactViewport" | "exactGeometry"))
}

/// Whether an action or a link opens another window.
pub fn opens_windows(plan: &Plan) -> bool {
    exact_core_link::plan_opens_windows(plan, &["https://"])
}

/// Whether a link opens another window.
pub fn links_windows(plan: &Plan) -> bool {
    exact_core_link::plan_links_windows(plan, &["https://"])
}

/// Whether several windows of the app share its collection. Only the presenter of such an app
/// links the code for it.
pub fn shares_collection(app: &App, plan: &Plan) -> bool {
    let provider = app.provider(plan);
    #[cfg(feature = "providers")]
    let linked =
        matches!(&app.payload, Some(Payload::Providers(data)) if data.collection.is_some());
    #[cfg(not(feature = "providers"))]
    let linked = false;
    (linked || provider.collection()) && opens_windows(plan)
}

/// Refuse an app with a collection or an account that opens windows and cannot have several.
pub(super) fn opens_beside_records(app: &App, plan: &Plan) -> Result<(), String> {
    #[cfg(feature = "account")]
    let signs_in = matches!(app.payload, Some(Payload::Account(_)));
    #[cfg(not(feature = "account"))]
    let signs_in = {
        let _ = app;
        false
    };
    let one = match signs_in {
        true => "an account",
        false if plan.route_guards.is_empty() => {
            return match cfg!(feature = "collection-windows") {
                true => Ok(()),
                false => Err(COLLECTION_WINDOWS_REPAIR.into()),
            }
        }
        false => "a collection and a route guard",
    };
    Err(format!("An app with {one} has one window on Linux, because a sign-out reaches only the window that asks for it. Remove `openWindow` and the `window` and `target` attributes on links to its pages from its Linux entry."))
}

/// Whether an element answers a secondary click. Only some presenters link the code for it.
pub fn context_menus(plan: &Plan) -> bool {
    plan.handlers
        .iter()
        .any(|h| h.event == exact_plan::EventKind::Contextmenu)
        || plan.bindings.iter().any(|b| {
            b.kind == exact_plan::BindingKind::Prop
                && b.id == exact_schema::PropId::ContextPopover as u16
        })
}

/// Whether an app needs a presenter with the `context-menus` feature, which also shows panels.
pub fn context_presenter(plan: &Plan) -> bool {
    context_menus(plan) || super::panels(plan) || popover_actions(plan)
}

/// Whether an app needs a presenter with the `popover-commands` feature. A build without it
/// refuses the commands and `toggle` by its links.
pub fn popover_actions(plan: &Plan) -> bool {
    #[cfg(feature = "popover-commands")]
    return super::popovers::used(plan);
    #[cfg(not(feature = "popover-commands"))]
    {
        let _ = plan;
        false
    }
}

/// Whether this build admits menus in a window that shows a collection.
pub(super) const COLLECTION_MENUS: bool = cfg!(all(
    feature = "collections",
    any(feature = "commands", feature = "providers")
));

/// Whether an app needs the window with commands for more than a menu.
#[cfg(feature = "wall-clock")]
pub(super) fn needs_commands(plan: &Plan, needs: &Interactions) -> bool {
    needs.collection_commands || needs.other_commands || opens_browser(plan)
}

/// Whether an app has a panel, or a menu that no button of the page opens.
pub(super) fn pointed_menus(plan: &Plan) -> bool {
    context_presenter(plan) || (cfg!(feature = "tray") && super::status_item(plan))
}

/// Whether a button opens or closes a menu.
pub fn menus(plan: &Plan) -> bool {
    let mut bindings = plan.bindings.iter();
    bindings.any(|b| exact_core_plan::BindingKey::is_prop(&b, exact_schema::PropId::Popovertarget))
}

/// An older presenter must reject a bundle even when the listener mounts later.
pub fn field_groups(plan: &Plan) -> bool {
    use exact_plan::EventKind::{Focusin, Focusout};
    plan.handlers
        .iter()
        .any(|h| matches!(h.event, Focusin | Focusout))
}

/// Window services that can also own a gesture runtime (LLP 1231.000 D9).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MotionWindow {
    Commands,
    /// A device-local collection, whose boxes move without a gesture.
    Origin,
    /// As `Origin`, for an app that signs its person in.
    #[cfg(feature = "account")]
    Account,
    #[cfg(all(feature = "account", feature = "script"))]
    AccountScript,
    Local,
    Reads,
    Sends,
    #[cfg(feature = "script")]
    Script,
    #[cfg(feature = "script")]
    ScriptHttp,
    #[cfg(feature = "documents")]
    Documents,
}

impl MotionWindow {
    fn identity(self) -> (Provider, &'static str, &'static str) {
        match self {
            Self::Commands => (
                Provider::Commands,
                "commands-motion-v4",
                "exact-linux-commands-motion",
            ),
            Self::Origin => (
                Provider::OriginCommands,
                "origin-motion-v1",
                "exact-linux-origin-motion",
            ),
            #[cfg(feature = "account")]
            Self::Account => (
                Provider::AccountCommands,
                "account-motion-v1",
                "exact-linux-account-motion",
            ),
            #[cfg(all(feature = "account", feature = "script"))]
            Self::AccountScript => (
                Provider::AccountScript,
                "account-script-motion-v1",
                "exact-linux-account-script-motion",
            ),
            Self::Local => (
                Provider::LocalCommands,
                "local-motion-v4",
                "exact-linux-local-motion",
            ),
            Self::Reads => (
                Provider::ReadsCommands,
                "reads-motion-v4",
                "exact-linux-reads-motion",
            ),
            Self::Sends => (
                Provider::SendsCommands,
                "sends-motion-v4",
                "exact-linux-sends-motion",
            ),
            #[cfg(feature = "script")]
            Self::Script => (
                Provider::Script,
                "script-motion-v4",
                "exact-linux-script-motion",
            ),
            #[cfg(feature = "script")]
            Self::ScriptHttp => (
                Provider::ScriptHttp,
                "script-http-motion-v1",
                "exact-linux-script-http-motion",
            ),
            #[cfg(feature = "documents")]
            Self::Documents => (
                Provider::Documents,
                "documents-motion-v4",
                "exact-linux-documents-motion",
            ),
        }
    }

    pub fn presenter(self, motion: bool) -> Provider {
        if motion {
            Provider::MotionWindow(self)
        } else {
            self.identity().0
        }
    }
}

/// A D15 window shares one service across its sessions.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DataWindow {
    Local,
    Reads,
    Sends,
    #[cfg(feature = "script")]
    Script,
    /// An app.ts that sends requests, whose replies can be files of the app.
    #[cfg(feature = "script")]
    ScriptHttp,
}

impl DataWindow {
    fn identity(self) -> (MotionWindow, &'static str, &'static str) {
        match self {
            Self::Local => (
                MotionWindow::Local,
                "local-transfer-v4",
                "exact-linux-local-transfer",
            ),
            Self::Reads => (
                MotionWindow::Reads,
                "reads-transfer-v4",
                "exact-linux-reads-transfer",
            ),
            Self::Sends => (
                MotionWindow::Sends,
                "sends-transfer-v4",
                "exact-linux-sends-transfer",
            ),
            #[cfg(feature = "script")]
            Self::Script => (
                MotionWindow::Script,
                "script-transfer-v2",
                "exact-linux-script-transfer",
            ),
            #[cfg(feature = "script")]
            Self::ScriptHttp => (
                MotionWindow::ScriptHttp,
                "script-http-transfer-v2",
                "exact-linux-script-http-transfer",
            ),
        }
    }

    pub fn presenter(self, motion: bool, transfer: bool) -> Provider {
        if transfer && !motion {
            Provider::DataTransfer(self)
        } else {
            self.identity().0.presenter(motion)
        }
    }
}

impl Provider {
    #[cfg(feature = "transfers")]
    pub(super) fn query_drops(self, app: &App) -> bool {
        #[cfg(feature = "providers")]
        if let Some(Payload::Providers(data)) = &app.payload {
            return data.has_queries();
        }
        let _ = app;
        self.query_window()
    }

    /// Whether this presenter links the motion runtime.
    pub(super) fn supports_motion(self) -> bool {
        match self {
            Self::Motion | Self::MotionWindow(_) => true,
            #[cfg(feature = "data-actor")]
            Self::ScriptActor => true,
            #[cfg(feature = "query-motion")]
            Self::QueryCommands => true,
            #[cfg(feature = "app-code")]
            Self::AppCode | Self::AppCodeHttp => true,
            #[cfg(all(feature = "script", feature = "app-code"))]
            Self::ScriptAppCode | Self::ScriptAppCodeHttp => true,
            _ => false,
        }
    }

    /// Whether the presenter keeps the client of `dataActor` for its window.
    #[cfg(feature = "data-actor")]
    pub fn keeps_client(self) -> bool {
        #[cfg(feature = "providers")]
        if self == Self::Providers {
            return true;
        }
        matches!(self, Self::ScriptActor | Self::OriginScriptActor)
            || self.base() == Self::Documents
    }

    /// Whether the presenter links an outbound HTTP client for app code or `app.ts`.
    #[cfg(any(feature = "script", feature = "app-code"))]
    pub fn app_http(self) -> bool {
        match self {
            #[cfg(feature = "script")]
            Self::ScriptHttp
            | Self::OriginScriptHttp
            | Self::MotionWindow(MotionWindow::ScriptHttp)
            | Self::DataTransfer(DataWindow::ScriptHttp) => true,
            #[cfg(feature = "data-actor")]
            Self::ScriptActor | Self::OriginScriptActor => true,
            #[cfg(feature = "app-code")]
            Self::AppCodeHttp => true,
            #[cfg(all(feature = "script", feature = "app-code"))]
            Self::ScriptAppCodeHttp => true,
            _ => false,
        }
    }

    /// Whether a window of this presenter sends `beforeunload`.
    pub(super) fn before_unload(self) -> bool {
        match self.base() {
            #[cfg(feature = "script")]
            Self::Script => true,
            #[cfg(feature = "documents")]
            Self::Documents => true,
            #[cfg(feature = "app-code")]
            Self::AppCode => true,
            #[cfg(all(feature = "script", feature = "app-code"))]
            Self::ScriptAppCode => true,
            #[cfg(feature = "wall-clock")]
            Self::TimedFacts => true,
            #[cfg(feature = "facts")]
            Self::Facts => true,
            #[cfg(feature = "queries")]
            Self::Queries => true,
            #[cfg(feature = "query-clock")]
            Self::TimedQueries => true,
            base => matches!(
                base,
                Self::Plain
                    | Self::Commands
                    | Self::Motion
                    | Self::Local
                    | Self::LocalCommands
                    | Self::Reads
                    | Self::ReadsCommands
                    | Self::Sends
                    | Self::SendsCommands
            ),
        }
    }

    pub fn base(self) -> Self {
        match self {
            #[cfg(feature = "script")]
            Self::OriginScript | Self::OriginScriptHttp => Self::Origin,
            Self::OriginCommands => Self::Origin,
            #[cfg(all(feature = "account", feature = "script"))]
            Self::AccountScript => Self::Account,
            #[cfg(feature = "account")]
            Self::AccountCommands => Self::Account,
            #[cfg(feature = "wall-clock")]
            Self::TimedCommands => Self::TimedFacts,
            #[cfg(feature = "query-clock")]
            Self::QueryCommands => Self::TimedQueries,
            #[cfg(feature = "script")]
            Self::ScriptHttp => Self::Script,
            #[cfg(feature = "data-actor")]
            Self::ScriptActor => Self::Script,
            #[cfg(feature = "data-actor")]
            Self::OriginScriptActor => Self::Origin,
            #[cfg(feature = "app-code")]
            Self::AppCodeHttp => Self::AppCode,
            #[cfg(all(feature = "script", feature = "app-code"))]
            Self::ScriptAppCodeHttp => Self::ScriptAppCode,
            Self::Transfer => Self::Commands,
            Self::DataTransfer(window) => window.identity().0.presenter(false).base(),
            Self::MotionWindow(window) => window.identity().0.base(),
            provider => provider,
        }
    }

    pub fn origin(commands: bool) -> Self {
        if commands {
            Self::OriginCommands
        } else {
            Self::Origin
        }
    }

    #[cfg(feature = "account")]
    pub fn account(commands: bool) -> Self {
        if commands {
            Self::AccountCommands
        } else {
            Self::Account
        }
    }

    /// Whether the window signs its person in.
    pub(super) fn signs_in(self) -> bool {
        #[cfg(feature = "account")]
        return self.base() == Self::Account;
        #[cfg(not(feature = "account"))]
        false
    }

    pub fn collection(self) -> bool {
        match self.base() {
            Self::Origin => true,
            #[cfg(feature = "account")]
            Self::Account => true,
            _ => false,
        }
    }

    /// Whether the window makes the app's declared requests itself, and so can keep their pictures.
    #[cfg(feature = "picture-cache")]
    pub(super) fn requests(self) -> bool {
        use Provider::*;
        self.query_window() || matches!(self.base(), Reads | Sends | ReadsCommands | SendsCommands)
    }

    pub fn data_commands(self) -> bool {
        matches!(
            self.base(),
            Self::LocalCommands | Self::ReadsCommands | Self::SendsCommands
        )
    }

    /// Whether this presenter answers the resources of an app with its Rust crate.
    pub(super) fn queries(self) -> bool {
        match self {
            #[cfg(feature = "queries")]
            Self::Queries => true,
            #[cfg(feature = "query-clock")]
            Self::TimedQueries | Self::QueryCommands => true,
            _ => false,
        }
    }

    /// Whether this is the window with commands of an app with Rust queries.
    pub fn query_window(self) -> bool {
        #[cfg(feature = "query-clock")]
        return self == Self::QueryCommands;
        #[cfg(not(feature = "query-clock"))]
        false
    }

    pub(super) fn context_menus(self) -> bool {
        self.queries() || self.status_items()
    }

    /// Whether this presenter puts status items in a panel. Each such presenter also opens
    /// context menus.
    pub fn status_items(self) -> bool {
        match self {
            #[cfg(feature = "providers")]
            Self::Providers => return true,
            #[cfg(feature = "wall-clock")]
            Self::TimedCommands => return true,
            #[cfg(feature = "query-clock")]
            Self::QueryCommands => return true,
            _ if self.collection() => return COLLECTION_MENUS,
            _ => {}
        }
        match self.base() {
            Self::Commands => true,
            #[cfg(feature = "script")]
            Self::Script => true,
            #[cfg(feature = "documents")]
            Self::Documents => true,
            #[cfg(feature = "app-code")]
            Self::AppCode => true,
            #[cfg(all(feature = "script", feature = "app-code"))]
            Self::ScriptAppCode => true,
            base => base.data_commands(),
        }
    }

    /// Whether this presenter links the pointer events and the selection of paragraphs.
    pub(super) fn sends_pointers(self) -> bool {
        match self.base() {
            Self::Commands => true,
            #[cfg(feature = "wall-clock")]
            _ if self == Self::TimedCommands => true,
            #[cfg(feature = "query-clock")]
            _ if self == Self::QueryCommands => true,
            #[cfg(feature = "script")]
            Self::Script => true,
            #[cfg(feature = "documents")]
            Self::Documents => true,
            #[cfg(feature = "app-code")]
            Self::AppCode => true,
            #[cfg(all(feature = "script", feature = "app-code"))]
            Self::ScriptAppCode => true,
            base => base.data_commands(),
        }
    }

    pub(super) fn submits(self) -> bool {
        matches!(self.base(), Self::Sends | Self::SendsCommands)
    }

    #[cfg(feature = "facts")]
    pub fn is_facts(self) -> bool {
        match self.base() {
            Self::Facts => true,
            #[cfg(feature = "wall-clock")]
            Self::TimedFacts => true,
            _ => false,
        }
    }

    #[cfg(feature = "activity-queries")]
    pub fn has_activities(self) -> bool {
        self.has_drawing() || matches!(self, Self::Activities | Self::ActivityQueries)
    }

    #[cfg(feature = "activity-queries")]
    pub(super) fn has_drawing(self) -> bool {
        #[cfg(feature = "drawing-activities")]
        if self == Self::DrawingActivities {
            return true;
        }
        false
    }

    pub fn protocol(self) -> String {
        let flavor = match self {
            #[cfg(feature = "providers")]
            Self::Providers => "rust-module-v4",
            #[cfg(feature = "activities")]
            Self::Activities => "local-activities-v1",
            #[cfg(feature = "activity-queries")]
            Self::ActivityQueries => "activity-queries-v1",
            #[cfg(feature = "drawing-activities")]
            Self::DrawingActivities => "drawing-activities-v1",
            #[cfg(feature = "wall-clock")]
            Self::TimedFacts => "timed-facts-v1",
            #[cfg(feature = "wall-clock")]
            Self::TimedCommands => "timed-commands-v2",
            #[cfg(feature = "facts")]
            Self::Facts => "embedded-facts-v1",
            #[cfg(feature = "signed-live")]
            Self::Live => "signed-live-v1",
            #[cfg(feature = "queries")]
            Self::Queries => "rust-queries-v1",
            #[cfg(feature = "query-clock")]
            Self::TimedQueries => "timed-rust-queries-v1",
            #[cfg(feature = "query-clock")]
            Self::QueryCommands => "query-commands-v1",
            Self::Regions => "private-regions-v1",
            Self::World(world) => &world.protocol(),
            Self::Origin => "origin-v2",
            #[cfg(feature = "script")]
            Self::OriginScript => "origin-script-v3",
            #[cfg(feature = "script")]
            Self::OriginScriptHttp => "origin-script-http-v1",
            Self::OriginCommands => "origin-commands-v8",
            #[cfg(feature = "account")]
            Self::Account => "account-v4",
            #[cfg(all(feature = "account", feature = "script"))]
            Self::AccountScript => "account-script-v5",
            #[cfg(feature = "account")]
            Self::AccountCommands => "account-commands-v10",
            #[cfg(feature = "script")]
            Self::Script => "script-v7",
            #[cfg(feature = "script")]
            Self::ScriptHttp => "script-http-v1",
            #[cfg(feature = "data-actor")]
            Self::ScriptActor => "script-actor-v1",
            #[cfg(feature = "data-actor")]
            Self::OriginScriptActor => "origin-script-actor-v1",
            #[cfg(feature = "app-code")]
            Self::AppCode => "app-code-v1",
            #[cfg(feature = "app-code")]
            Self::AppCodeHttp => "app-code-http-v1",
            #[cfg(all(feature = "script", feature = "app-code"))]
            Self::ScriptAppCode => "script-app-code-v1",
            #[cfg(all(feature = "script", feature = "app-code"))]
            Self::ScriptAppCodeHttp => "script-app-code-http-v1",
            #[cfg(feature = "documents")]
            Self::Documents => "documents-v5",
            Self::Motion => "motion-v3",
            Self::MotionWindow(window) => window.identity().1,
            Self::Transfer => "transfer-v6",
            Self::DataTransfer(window) => window.identity().1,
            Self::Plain => "plain-v2",
            Self::Commands => "commands-v8",
            Self::Local => "local-v1",
            Self::Reads => "reads-v1",
            Self::Sends => "sends-v1",
            Self::LocalCommands => "local-commands-v5",
            Self::ReadsCommands => "reads-commands-v5",
            Self::SendsCommands => "sends-commands-v5",
        };
        format!(
            "linux-x86_64/gtk4-v22/{}/{:016x}/{:016x}/{flavor}",
            env!("CARGO_PKG_VERSION"),
            exact_plan::FORMAT_DIGEST,
            exact_schema::SCHEMA_DIGEST
        )
    }

    pub fn runner(self) -> &'static str {
        match self {
            #[cfg(feature = "providers")]
            Self::Providers => "exact-linux-provider",
            #[cfg(feature = "activities")]
            Self::Activities => "exact-linux-activities",
            #[cfg(feature = "activity-queries")]
            Self::ActivityQueries => "exact-linux-activity-queries",
            #[cfg(feature = "drawing-activities")]
            Self::DrawingActivities => "exact-linux-drawing-activities",
            #[cfg(feature = "wall-clock")]
            Self::TimedFacts => "exact-linux-timed-facts",
            #[cfg(feature = "wall-clock")]
            Self::TimedCommands => "exact-linux-timed-commands",
            #[cfg(feature = "facts")]
            Self::Facts => "exact-linux-facts",
            #[cfg(feature = "signed-live")]
            Self::Live => "exact-linux-updates",
            #[cfg(feature = "queries")]
            Self::Queries => "exact-linux-queries",
            #[cfg(feature = "query-clock")]
            Self::TimedQueries => "exact-linux-timed-queries",
            #[cfg(feature = "query-clock")]
            Self::QueryCommands => "exact-linux-query-commands",
            Self::Regions => "exact-linux-regions",
            Self::World(world) => world.runner(),
            Self::Origin => "exact-linux-origin",
            #[cfg(feature = "script")]
            Self::OriginScript => "exact-linux-origin-script",
            #[cfg(feature = "script")]
            Self::OriginScriptHttp => "exact-linux-origin-script-http",
            Self::OriginCommands => "exact-linux-origin-commands",
            #[cfg(feature = "account")]
            Self::Account => "exact-linux-account",
            #[cfg(all(feature = "account", feature = "script"))]
            Self::AccountScript => "exact-linux-account-script",
            #[cfg(feature = "account")]
            Self::AccountCommands => "exact-linux-account-commands",
            #[cfg(feature = "script")]
            Self::Script => "exact-linux-script",
            #[cfg(feature = "script")]
            Self::ScriptHttp => "exact-linux-script-http",
            #[cfg(feature = "data-actor")]
            Self::ScriptActor => "exact-linux-script-actor",
            #[cfg(feature = "data-actor")]
            Self::OriginScriptActor => "exact-linux-origin-script-actor",
            #[cfg(feature = "app-code")]
            Self::AppCode => "exact-linux-app-code",
            #[cfg(feature = "app-code")]
            Self::AppCodeHttp => "exact-linux-app-code-http",
            #[cfg(all(feature = "script", feature = "app-code"))]
            Self::ScriptAppCode => "exact-linux-script-app-code",
            #[cfg(all(feature = "script", feature = "app-code"))]
            Self::ScriptAppCodeHttp => "exact-linux-script-app-code-http",
            #[cfg(feature = "documents")]
            Self::Documents => "exact-linux-documents",
            Self::Motion => "exact-linux-motion",
            Self::MotionWindow(window) => window.identity().2,
            Self::Transfer => "exact-linux-transfer",
            Self::DataTransfer(window) => window.identity().2,
            Self::Plain => "exact-linux-desktop",
            Self::Commands => "exact-linux-commands",
            Self::Local => "exact-linux-local",
            Self::Reads => "exact-linux-reads",
            Self::Sends => "exact-linux-sends",
            Self::LocalCommands => "exact-linux-local-commands",
            Self::ReadsCommands => "exact-linux-reads-commands",
            Self::SendsCommands => "exact-linux-sends-commands",
        }
    }
}

impl App {
    /// Whether the app needs the player. No program that the app builds for itself has one.
    #[cfg(feature = "account")]
    fn account_moves(&self, plan: &Plan) -> bool {
        #[cfg(feature = "app-code")]
        if self.app_code.is_some() {
            return false;
        }
        super::motion::used(plan)
    }

    pub fn provider(&self, plan: &Plan) -> Provider {
        if self.regions.is_some() {
            return Provider::Regions;
        }
        if let Some(world) = self.world {
            return Provider::World(world);
        }
        match &self.payload {
            #[cfg(feature = "providers")]
            Some(Payload::Providers(_)) => return Provider::Providers,
            #[cfg(all(feature = "providers", feature = "account"))]
            Some(Payload::Account(a)) if a.linked.is_some() => return Provider::Providers,
            #[cfg(feature = "activities")]
            Some(Payload::Activities(_)) => return Provider::Activities,
            #[cfg(feature = "drawing-activities")]
            Some(Payload::ActivityQueries(_, r)) if r.drawing.is_some() => {
                return Provider::DrawingActivities
            }
            #[cfg(feature = "activity-queries")]
            Some(Payload::ActivityQueries(..)) => return Provider::ActivityQueries,
            #[cfg(feature = "wall-clock")]
            Some(Payload::Facts(_)) => {
                return if needs_commands(plan, &self.uses(plan))
                    || pointed_menus(plan)
                    || self.workspace.is_some()
                {
                    Provider::TimedCommands
                } else if services::needs_clock(plan) {
                    Provider::TimedFacts
                } else {
                    Provider::Facts
                };
            }
            #[cfg(all(feature = "facts", not(feature = "wall-clock")))]
            Some(Payload::Facts(_)) => return Provider::Facts,
            #[cfg(feature = "signed-live")]
            Some(Payload::Live(_)) => return Provider::Live,
            #[cfg(feature = "queries")]
            Some(Payload::Queries(_)) => return live::provider(self, plan),
            #[cfg(feature = "script")]
            Some(Payload::Script(module)) => {
                #[cfg(feature = "data-actor")]
                if !self.data_actor.is_empty() {
                    return Provider::ScriptActor;
                }
                #[cfg(feature = "app-code")]
                if let Some(code) = &self.app_code {
                    return match code.http || super::script::sends(module) {
                        true => Provider::ScriptAppCodeHttp,
                        false => Provider::ScriptAppCode,
                    };
                }
                let motion = interactions(plan, false).motion;
                let window = match super::script::sends(module) {
                    true => DataWindow::ScriptHttp,
                    false => DataWindow::Script,
                };
                let transfer = exact_core_plan::native_tables::plan_uses_transfers(plan);
                return window.presenter(motion, transfer);
            }
            #[cfg(feature = "documents")]
            Some(Payload::Documents(..)) => {
                return MotionWindow::Documents.presenter(interactions(plan, false).motion)
            }
            #[cfg(feature = "script")]
            Some(Payload::DeviceScript(_, module)) => {
                #[cfg(feature = "data-actor")]
                if !self.data_actor.is_empty() {
                    return Provider::OriginScriptActor;
                }
                return match super::script::sends(module) {
                    true => Provider::OriginScriptHttp,
                    false => Provider::OriginScript,
                };
            }
            Some(Payload::Device(_)) if super::motion::used(plan) => {
                return MotionWindow::Origin.presenter(true)
            }
            Some(Payload::Device(_)) => return Provider::origin(super::origin::window(plan)),
            #[cfg(all(feature = "account", feature = "script"))]
            Some(Payload::Account(a)) if a.module.is_some() => {
                return MotionWindow::AccountScript.presenter(self.account_moves(plan))
            }
            #[cfg(feature = "account")]
            Some(Payload::Account(_)) if self.account_moves(plan) => {
                return MotionWindow::Account.presenter(true)
            }
            #[cfg(feature = "account")]
            Some(Payload::Account(_)) => return Provider::account(super::origin::window(plan)),
            None =>
            {
                #[cfg(feature = "app-code")]
                if let Some(code) = &self.app_code {
                    return match code.http {
                        true => Provider::AppCodeHttp,
                        false => Provider::AppCode,
                    };
                }
            }
        }
        let Interactions {
            motion,
            collection_commands,
            other_commands,
            ..
        } = self.uses(plan);
        let mut window = collection_commands
            || other_commands
            || self.workspace.is_some()
            || pointed_menus(plan)
            || opens_browser(plan);
        let mut self_contained =
            self.binding.is_none() && !self.images.remote() && plan.fetches.is_empty();
        let mut viewport = false;
        for source in plan.sources.iter() {
            match plan.str(source.name) {
                "exactViewport" => viewport = true,
                exact_plan::FRAMES => window = true,
                "exactGeometry" if list_geometry(plan) => window = true,
                "exactPage" => {}
                name if self.surfaces.is_some() && super::surfaces::answers(name) => {}
                _ => self_contained = false,
            }
        }
        let transfer = exact_core_plan::native_tables::plan_uses_transfers(plan);
        if self_contained {
            if !motion && transfer {
                return Provider::Transfer;
            }
            return if window {
                MotionWindow::Commands.presenter(motion)
            } else if motion {
                Provider::Motion
            } else {
                Provider::Plain
            };
        }
        let select = |base, service: DataWindow| {
            if window || viewport || motion || transfer {
                service.presenter(motion, transfer)
            } else {
                base
            }
        };
        if self.binding.is_some() {
            select(Provider::Local, DataWindow::Local)
        } else if plan
            .fetches
            .iter()
            .any(|f| !matches!(plan.str(f.method), "GET" | "socket"))
        {
            select(Provider::Sends, DataWindow::Sends)
        } else {
            select(Provider::Reads, DataWindow::Reads)
        }
    }
}

#[test]
fn a_select_takes_headings_and_second_lines_and_a_textarea_no_rows() {
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.types","name":"Types"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let check = |view: &str| {
        let source = format!("component App:\n  state kind = \"\"\n  view:\n    column:\n{view}");
        crate::describe(root.path(), &contract::compile(&source).unwrap(), false).map(|_| ())
    };
    let select = r#"      select bind=kind aria-label="Type":
        optgroup label="Suggested":
          option value="listening":
            text "Listening"
            text "Audio on front"
"#;
    assert_eq!(check(select), Ok(()));
    let live = r#"      select bind=kind aria-label="Type":
        for id in ["a", "b"] key=id:
          option id value=id
"#;
    assert_eq!(check(live), Ok(()));
    let field = "      textarea bind=kind rows=3 aria-label=\"Notes\"\n";
    assert!(check(field).unwrap_err().contains("`rows`"));
}

#[test]
fn a_command_that_opens_a_picker_selects_the_window_that_runs_it() {
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.import","name":"Import"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let windows = ["showPicker(chosen ? \"docs\" : \"day\")", "chosen = true"].map(|command| {
        let source = format!(
            r#"component App:
  state chosen = false
  action choose:
    {command}
  view:
    column:
      text chosen.toString()
      button "Import" press=choose
"#
        );
        let plan = contract::compile(&source).unwrap();
        let app = crate::describe(root.path(), &plan, false).unwrap();
        (
            interactions(&plan, false).collection_commands,
            package_protocol(&app, &plan),
        )
    });
    let [(runs, protocol), (without, plain)] = windows;
    assert!(runs && protocol.contains("-picker"), "{protocol}");
    assert!(!without && !plain.contains("-picker"), "{plain}");
}

#[test]
fn an_action_that_awaits_a_motion_requires_a_presenter_that_reports_its_end() {
    let root = tempfile::tempdir().unwrap();
    let manifest = r#"{"app":{"id":"org.example.deck","name":"Deck"}}"#;
    std::fs::write(root.path().join("app.json"), manifest).unwrap();
    let [awaits, plain] = ["motion(\"card\", then=next)", "away = false"].map(|command| {
        let source = format!(
            r#"component App:
  state away = false
  action next:
    away = false
  action grade:
    away = true
    {command}
  view:
    button "Grade" id="card" press=grade opacity=(away ? 0 : 1) transition="opacity 200ms"
"#
        );
        let plan = contract::compile(&source).unwrap();
        let app = crate::describe(root.path(), &plan, false).unwrap();
        package_protocol(&app, &plan)
    });
    assert!(awaits.contains("-ends"), "{awaits}");
    assert!(!plain.contains("-ends"), "{plain}");
}

#[test]
fn seeded_a_select_action_requires_a_presenter_that_reports_formats() {
    use sha2::{Digest, Sha256};
    let root = tempfile::tempdir().unwrap();
    let package = |select: &str| {
        let source = format!(
            r#"component App:
  state formats = ""
  action remember(s: MarkdownSelection):
    formats = s.formats
  view:
    column:
      textarea aria-label="Draft" value="**a**" markup="markdown"{select}
      text formats
"#
        );
        let plan = contract::compile(&source).unwrap();
        let app = crate::describe(root.path(), &plan, false).unwrap();
        crate::encode(&app, &plan).unwrap()
    };
    let mark = b"-formats";
    let marked = |bytes: &[u8]| bytes.windows(mark.len()).position(|w| w == mark);
    assert_eq!(marked(&package("")), None);
    let mut bytes = package(" select=remember");
    crate::decode(&bytes).unwrap();
    let at = marked(&bytes).unwrap();
    bytes.drain(at..at + mark.len());
    let digest = Sha256::digest(&bytes[32..]);
    bytes[..32].copy_from_slice(&digest);
    let refused = crate::decode(&bytes).err();
    assert_eq!(refused.as_deref(), Some("incompatible Linux application"));
}

#[test]
fn only_a_window_that_asks_admits_a_close_guard() {
    let source = r#"component App:
  action before:
    preventDefault()
  view:
    column beforeunload=before:
      text "Draft"
"#;
    let plan = contract::compile(source).unwrap();
    let root = tempfile::tempdir().unwrap();
    let app = crate::describe(root.path(), &plan, false).unwrap();
    let refused = |change: &dyn Fn(&mut App)| {
        let mut app = app.clone();
        change(&mut app);
        crate::admit::<false, true>(&mut app, &plan).unwrap_err() == BEFORE_UNLOAD_REFUSAL
    };
    assert!(refused(&|app| app.world = Some(crate::World::ChronoBounce)));
    assert!(refused(&|app| {
        app.regions = Some(crate::regions::Profile::Assistant)
    }));
    #[cfg(feature = "activities")]
    assert!(refused(&|app| {
        app.payload = Some(Payload::Activities(Vec::new()))
    }));
    for provider in [
        Provider::Origin,
        Provider::OriginCommands,
        #[cfg(feature = "account")]
        Provider::Account,
        #[cfg(feature = "signed-live")]
        Provider::Live,
        #[cfg(feature = "activity-queries")]
        Provider::ActivityQueries,
        #[cfg(feature = "drawing-activities")]
        Provider::DrawingActivities,
    ] {
        assert!(!provider.before_unload(), "{provider:?}");
    }
}
