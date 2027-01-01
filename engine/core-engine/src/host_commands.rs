use super::*;
use exact_core_plan::{host_facts::NATIVE_SHARE, ListName};
use HostCommand::*;

mod arguments;
use arguments::*;
mod targets;

/// Ordered host command delivered after revision apply (`LLP 1258.001` D3).
/// A field name becomes a node only after the turn has projected its scene.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShareRequest<Id> {
    pub origin: Option<u32>,
    pub title: String,
    pub text: String,
    pub url: Option<String>,
    pub pictures: Vec<Id>,
    /// Each path follows this many pictures. The host must check its installed grants before use.
    #[cfg(any(test, exact_share_files))]
    pub paths: Vec<(usize, String)>,
    #[cfg(any(not(exact_core_product), exact_share_html))]
    pub html: String,
    /// The element that the sheet shows in place of what it sends.
    #[cfg(any(not(exact_core_product), exact_share_preview))]
    pub preview: Option<Id>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextReplacement {
    pub text: String,
    pub range: Option<[u32; 2]>,
    pub selection: ReplacementSelection,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ReplacementSelection {
    Preserve = 0,
    Select = 1,
    Start = 2,
    End = 3,
}

/// What an action asks of the page in an `iframe` (LLP 1020.002 D3).
#[cfg(all(exact_native, any(exact_android_frames, exact_document_commands)))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FrameCommand {
    Reload,
    #[cfg(exact_android_frames)]
    Navigate(Box<str>),
    #[cfg(exact_android_frames)]
    Traverse(i32),
    #[cfg(exact_android_frames)]
    Stop,
    /// Empties the partition of the page and loads the page again.
    #[cfg(exact_android_frames)]
    Clear,
    /// The answer to a message, by the number that the page host gave it.
    #[cfg(exact_android_frames)]
    Reply(i32, Box<str>),
    /// A text for a document of the app (LLP 1253.002 D4).
    #[cfg(exact_document_commands)]
    Post(Box<str>),
    /// The system's Find bar over the document (LLP 1253.002 D7).
    #[cfg(exact_document_commands)]
    Find,
}

#[cfg(any(exact_show_picker, not(exact_core_product)))]
pub(super) struct PickerActivation {
    opener: [u32; 2],
    time: f64,
    received: std::time::Instant,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HostCommand<Id = u32, Target = u32, Element = Id> {
    SetScheme(u8),
    Focus(Element),
    #[cfg(all(exact_native, exact_choice_keys))]
    ChoiceFocus(u32),
    #[cfg(all(exact_native, any(exact_android_frames, exact_document_commands)))]
    Frame(Element, FrameCommand),
    SelectText(Element),
    #[cfg(any(exact_show_picker, not(exact_core_product)))]
    ShowPicker {
        id: Element,
        opener: [u32; 2],
        file_only: bool,
    },
    ReplaceText(Element, Box<TextReplacement>),
    /// A Markdown command and its argument, for the selection of the named editor.
    Format(Element, Box<[String; 2]>),
    TextRange(Element, Box<TextRange>),
    #[cfg(any(not(exact_core_product), exact_text_ranges))]
    CommitRange(Box<crate::RangeCommit>),
    RemoveAllRanges,
    Blur,
    /// The next modal in the same action must see the editor resigned.
    #[cfg(any(exact_modal_blur, not(exact_core_product)))]
    BlurBeforeModal(Id),
    #[cfg(exact_field_commands)]
    BlurField(Element),
    FocusWindow,
    HideWindow,
    CloseWindow,
    CancelClose,
    #[cfg(exact_mac_relaunch)]
    Relaunch,
    SetWindowOpacity(u32, u32),
    SetWindowAlwaysOnTop(bool),
    SetWindowIgnoreMouseEvents(bool),
    SetPageZoom(u64),
    /// The window enters or leaves full screen.
    Fullscreen(bool),
    /// Top, right, bottom and left in layout units for the following aligned reveal.
    RevealInsets(Target, [i32; 4]),
    Reveal(Target, RevealPosition),
    #[cfg(any(not(exact_core_product), exact_reveal_results))]
    RevealTicket(u32, TicketTarget),
    /// The following share must answer this ticket, even if preparation fails.
    #[cfg(any(not(exact_core_product), exact_share_results))]
    ShareTicket(u64),
    /// A refused request still occupies its place in the ordered drain.
    Share(Option<Box<ShareRequest<Id>>>),
    /// Named scroll view and signed x/y distances as finite float bits. An empty name is the
    /// document scroller of the page in front.
    ScrollBy(Element, [u32; 2]),
    FlashScrollIndicators(Element),
    /// The `id` of an audio or a video and the bits of a finite second.
    #[cfg(any(not(exact_core_product), exact_audio_reports, exact_media_seek))]
    SeekMedia(Element, u64),
    /// The `id` of a canvas whose pixels become a file.
    #[cfg(any(not(exact_core_product), exact_canvas_capture))]
    CaptureCanvas(Element, Box<crate::CanvasCapture>),
    /// The `id` of a video to float above other apps, or none to close the floating window.
    #[cfg(any(not(exact_core_product), exact_video_picture))]
    FloatVideo(Option<Id>),
    /// The path of a file of the app, which the host checks, and the name that its viewer shows,
    /// empty for the name of the file.
    #[cfg(exact_show_file)]
    ShowFile(Box<(String, String)>),
    /// The authored URL. The host checks it, since only the host knows its schemes.
    OpenUrl(String),
    #[cfg(any(not(exact_core_product), exact_restart_session))]
    RestartSession(String),
    /// The receiver of a URL result, the address and whether to query without opening.
    #[cfg(any(not(exact_core_product), exact_url_results))]
    UrlResult {
        id: Id,
        url: Box<str>,
        query: bool,
    },
    /// The focus interval of the press, then the file's name, a NUL and the command's `id`, and
    /// the text.
    #[cfg(exact_mac_text_export)]
    TextExport(u32, Box<(String, String)>),
    /// The revision that carries this shows its changes without playing a transition.
    #[cfg(exact_motion_transaction)]
    StillTransitions,
    /// Answer this ticket when the motions that the carrying revision starts on the element have
    /// ended. Node 0 names no element, so nothing moves.
    #[cfg(any(not(exact_core_product), exact_motion_results))]
    AwaitMotion(u32, Id),
}

#[cfg(exact_motion_results)]
impl<Target, Element> HostCommand<String, Target, Element> {
    /// The ticket and the `id` that `motion("id", then=action)` carries.
    pub(super) fn await_motion(args: &[Value]) -> Option<Self> {
        let [ticket, id] = args else { return None };
        let id = id.as_str().unwrap_or_default().to_owned();
        Some(Self::AwaitMotion(ticket.as_number()? as u32, id))
    }
}

pub use exact_scene::selection_payload::RangeMode;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextRange {
    pub offsets: [u32; 2],
    pub mode: RangeMode,
    pub generation: u32,
    pub revision: u64,
    #[cfg(any(not(exact_core_product), exact_reveal_results))]
    pub ticket: u32,
}

impl TextRange {
    fn new(offsets: [u32; 2], mode: RangeMode) -> Self {
        Self {
            offsets,
            mode,
            generation: 0,
            revision: 0,
            #[cfg(any(not(exact_core_product), exact_reveal_results))]
            ticket: 0,
        }
    }

    /// The host answers this ticket with what the field has selected. Zero asks for no answer.
    pub fn ticket(&self) -> u32 {
        #[cfg(any(not(exact_core_product), exact_reveal_results))]
        return self.ticket;
        #[cfg(not(any(not(exact_core_product), exact_reveal_results)))]
        0
    }
}

/// What the host is told about a reveal's target before it starts.
#[cfg(any(not(exact_core_product), exact_reveal_results))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TicketTarget {
    Shown = 0,
    /// No reveal follows.
    Missing = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevealPosition {
    Align { block: u8, inline: u8, smooth: bool },
    Offset(u32),
}

pub(super) enum RevealTarget {
    Element(ElementName),
    Row(SlotId),
    #[cfg(all(exact_native, exact_choice_keys))]
    Choice(SlotId),
}

pub(super) type PendingHostCommand = HostCommand<String, RevealTarget, ElementName>;

/// The `id` that an action names, and the keyed rows around the element whose action ran. When
/// several elements have the `id`, the one that shares the most of these rows is meant.
#[derive(Default)]
pub(super) struct ElementName {
    pub(super) id: String,
    scope: Vec<String>,
}

impl ElementName {
    pub(super) fn new(id: &str, scope: &[String]) -> Self {
        Self {
            id: id.to_owned(),
            scope: scope.to_vec(),
        }
    }
}

pub(super) fn row_scope(core: &exact_core::CoreSession, slot: SlotId) -> Vec<String> {
    exact_core_plan::native_tables::invocation_scope(core, slot)
        .into_iter()
        .map(str::to_owned)
        .collect()
}

pub(super) struct CommandTarget {
    pub(super) node: u32,
    pub(super) slot: SlotId,
    pub(super) unique: bool,
    // Only a duplicate needs coverage, and only the winner can be compared again.
    covered: Option<bool>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum EditorCommand {
    Select,
    Range {
        offsets: [u32; 2],
        backward: bool,
        /// As [`TextRange::ticket`].
        ticket: u32,
    },
    Replace(Box<TextReplacement>),
    /// A Markdown command and its argument.
    Format(Box<[String; 2]>),
}

impl EditorCommand {
    /// Stands for a `setSelectionRange` whose arguments name no range.
    pub const NO_RANGE: Self = Self::Range {
        offsets: [0; 2],
        backward: false,
        ticket: 0,
    };

    pub fn read(name: &str, args: &[Value]) -> Option<(String, Self)> {
        use exact_core_plan::TextMethod;
        let method = exact_core_plan::text_method(name)?;
        let (id, args) = args.split_first()?;
        let id = id.as_str().filter(|s| !s.is_empty())?;
        let edit = match (method, args) {
            (TextMethod::Select, []) => Self::Select,
            (TextMethod::SelectionRange, [Value::Number(a), Value::Number(b), tail @ ..])
                if a.is_finite() && b.is_finite() && *a >= 0. && *b >= 0. =>
            {
                Self::Range {
                    offsets: [a.min(*b) as u32, *b as u32],
                    backward: range_mode(tail)? == RangeMode::Backward,
                    ticket: 0,
                }
            }
            (TextMethod::RangeText, args) => Self::Replace(replacement(args)?),
            (TextMethod::Format, args) => Self::Format(format_words(args)?),
            _ => return None,
        };
        Some((id.to_owned(), edit))
    }
}

/// What a host logs for a `scrollBy(x, y)` that finds nothing to scroll.
pub const NO_DOCUMENT_SCROLLER: &str = "scrollBy(x, y) moved nothing, because the page in front has no `scroll document`. Write `scroll document` on its scroller, or name a scroller with scrollBy(id, x, y).";

/// The distances of a `scrollBy`, as float bits.
pub fn scroll_delta(args: &[Value]) -> Option<[u32; 2]> {
    let [Value::Number(x), Value::Number(y)] = args else {
        return None;
    };
    let delta = [*x as f32, *y as f32];
    let finite = delta.iter().all(|v| v.is_finite());
    finite.then(|| delta.map(f32::to_bits))
}

fn element_command(name: &str, args: &[Value], scope: &[String]) -> Option<PendingHostCommand> {
    #[cfg(any(exact_page_scroll, not(exact_core_product)))]
    if name == "scrollBy" && args.len() == 2 {
        return Some(ScrollBy(ElementName::default(), scroll_delta(args)?));
    }
    let (id, args) = args.split_first()?;
    let id = id.as_str().filter(|s| !s.is_empty())?;
    let id = ElementName::new(id, scope);
    match (name, args) {
        // The app holds its documents, so there is no cache to ignore.
        #[cfg(all(exact_native, exact_document_commands))]
        ("reload", [_]) => Some(Frame(id, FrameCommand::Reload)),
        #[cfg(all(exact_native, exact_document_commands))]
        ("openFind", []) => Some(Frame(id, FrameCommand::Find)),
        #[cfg(all(exact_native, exact_android_frames))]
        ("reload", [Value::Option(None)]) => Some(Frame(id, FrameCommand::Reload)),
        #[cfg(all(exact_native, exact_android_frames))]
        ("navigate", [url]) => Some(Frame(id, FrameCommand::Navigate(url.as_str()?.into()))),
        #[cfg(all(exact_native, exact_android_frames))]
        ("traverseHistory", [Value::Number(delta)]) => {
            // `history.go` also drops a fraction and reads NaN as 0.
            Some(Frame(id, FrameCommand::Traverse(*delta as i32)))
        }
        #[cfg(all(exact_native, exact_android_frames))]
        ("stopLoading", []) => Some(Frame(id, FrameCommand::Stop)),
        #[cfg(all(exact_native, exact_android_frames))]
        ("clearStorageData", []) => Some(Frame(id, FrameCommand::Clear)),
        #[cfg(all(exact_native, exact_android_frames))]
        ("replyMessage", [text]) => {
            // The page host makes the id of a message from its `iframe` and a number.
            let (node, message) = id.id.split_once('.')?;
            let reply = FrameCommand::Reply(message.parse().ok()?, text.as_str()?.into());
            Some(Frame(ElementName::new(node, &[]), reply))
        }
        ("focus", _) => Some(Focus(id)),
        #[cfg(exact_field_commands)]
        ("blur", []) => Some(BlurField(id)),
        ("selectText", []) => Some(SelectText(id)),
        ("setSelectionRange", [Value::Number(a), Value::Number(b), tail @ ..])
            if a.is_finite() && b.is_finite() =>
        {
            Some(TextRange(
                id,
                Box::new(crate::TextRange::new(
                    [*a, *b].map(selection_offset),
                    match tail {
                        [_, side] if a == b => match side.as_str()? {
                            "upstream" => RangeMode::Upstream,
                            "downstream" => RangeMode::Downstream,
                            _ => return None,
                        },
                        _ => range_mode(tail)?,
                    },
                )),
            ))
        }
        ("setRangeText", args) => Some(ReplaceText(id, replacement(args)?)),
        ("format", args) => Some(Format(id, format_words(args)?)),
        #[cfg(any(not(exact_core_product), exact_audio_reports, exact_media_seek))]
        ("fastSeek", [Value::Number(second)]) if second.is_finite() => {
            Some(SeekMedia(id, second.to_bits()))
        }
        #[cfg(exact_canvas_capture)]
        ("captureScreenshot", args) => Some(CaptureCanvas(
            id,
            Box::new(crate::CanvasCapture::new(args)?),
        )),
        #[cfg(any(not(exact_core_product), exact_video_picture))]
        ("requestPictureInPicture", []) => Some(FloatVideo(Some(id.id))),
        ("flashScrollIndicators", []) => Some(FlashScrollIndicators(id)),
        ("scrollBy", delta) => Some(ScrollBy(id, scroll_delta(delta)?)),
        _ => None,
    }
}

pub(super) fn alignment(block: &Value, inline: &Value) -> [u8; 2] {
    let align = |v: &Value, default| match v.as_str() {
        Some("start") => 0,
        Some("center") => 1,
        Some("end") => 2,
        Some("nearest") => 3,
        _ => default,
    };
    [align(block, 0), align(inline, 3)]
}

pub(crate) fn reveal<const DATA: bool, const SELECT: u32>(
    session: &mut exact_core_plan::Session<DATA, SELECT>,
    args: &[Value],
    scope: &[String],
    covered: &[SlotId],
) -> Option<PendingHostCommand> {
    let options = |block: &Value, inline: &Value, behavior: &Value| {
        let [block, inline] = alignment(block, inline);
        RevealPosition::Align {
            block,
            inline,
            smooth: behavior.as_str() == Some("smooth"),
        }
    };
    let (target, position) = match args {
        [name, block, inline, behavior] => (
            RevealTarget::Element(ElementName::new(name.as_str()?, scope)),
            options(block, inline, behavior),
        ),
        [name, key, block, inline, behavior, outer, offset] => {
            let outer = (!matches!(outer, Value::Option(None))).then_some(outer);
            let position = match offset {
                Value::Number(n) if n.is_finite() && (*n as f32).is_finite() => {
                    RevealPosition::Offset((*n as f32).to_bits())
                }
                Value::Option(None) => options(block, inline, behavior),
                _ => return None,
            };
            let smooth = matches!(position, RevealPosition::Align { smooth: true, .. });
            let align = [
                block.as_str().unwrap_or("start"),
                inline.as_str().unwrap_or("nearest"),
            ];
            let (row, offset) = session
                .reveal_row(
                    ListName {
                        id: name.as_str()?,
                        covered,
                    },
                    key,
                    align,
                    outer,
                    offset.as_number(),
                    smooth,
                )
                .ok()??;
            let position = match offset {
                Some(offset) => RevealPosition::Offset((offset as f32).to_bits()),
                None => position,
            };
            (RevealTarget::Row(row), position)
        }
        _ => return None,
    };
    Some(Reveal(target, position))
}

impl<const DATA: bool, const EDITS: bool, const ROUTES: bool, const SELECT: u32>
    CoreEngine<DATA, EDITS, ROUTES, SELECT>
{
    /// A reload replaces the page before the host can resume its suspended request.
    #[cfg(all(
        exact_native,
        exact_document_commands,
        any(exact_reader_links, exact_reader_lost)
    ))]
    pub(super) fn reloads_page(&self, node: u32) -> bool {
        self.window.pending_host_commands.iter().any(|command| {
            matches!(command, Frame(id, FrameCommand::Reload)
                if self.named(id).is_some_and(|target| target.node == node))
        })
    }

    /// Deliver reveals, focus and frame commands in action order. URLs still
    /// wait for acknowledgement and the account check.
    #[cfg(any(
        exact_list_reveals,
        exact_field_commands,
        exact_android_frames,
        exact_media_seek,
        exact_canvas_capture,
        exact_motion_transaction,
        exact_show_picker,
        exact_video_picture
    ))]
    pub fn take_scene_commands(&mut self, shown: Acknowledgement, out: &mut Vec<HostCommand>) {
        if let Some((ack, commands)) = &mut self.window.in_flight_host_commands {
            if *ack == shown {
                out.extend(commands.extract_if(.., |c| match c {
                    #[cfg(all(exact_native, exact_android_frames))]
                    Frame(..) => true,
                    #[cfg(exact_media_seek)]
                    SeekMedia(..) => true,
                    #[cfg(exact_video_picture)]
                    FloatVideo(..) => true,
                    #[cfg(exact_canvas_capture)]
                    CaptureCanvas(..) => true,
                    #[cfg(exact_show_picker)]
                    ShowPicker { .. } => true,
                    #[cfg(exact_motion_transaction)]
                    StillTransitions => true,
                    Reveal(..) | RevealInsets(..) => cfg!(exact_list_reveals),
                    #[cfg(any(not(exact_core_product), exact_reveal_results))]
                    RevealTicket(..) => cfg!(exact_list_reveals),
                    ScrollBy(..) => cfg!(exact_list_reveals),
                    #[cfg(exact_field_commands)]
                    Focus(_) | Blur | BlurField(_) | SelectText(_) | TextRange(..) => true,
                    #[cfg(all(
                        exact_native,
                        exact_choice_keys,
                        exact_android_canvas,
                        exact_field_commands
                    ))]
                    ChoiceFocus(_) => true,
                    #[cfg(exact_field_commands)]
                    ReplaceText(..) => cfg!(exact_set_range_text),
                    #[cfg(exact_field_commands)]
                    Format(..) => cfg!(exact_markdown_field),
                    _ => false,
                }));
            }
        }
    }

    /// The motions that actions await in this scene, for a host that reads them with it. They stay
    /// until the scene is acknowledged, so a refusal still forgets them.
    #[cfg(exact_motion_results)]
    pub fn scene_motions(&self, shown: Acknowledgement) -> impl Iterator<Item = (u32, u32)> + '_ {
        let flight = self.window.in_flight_host_commands.as_ref();
        let commands = flight.filter(|(ack, _)| *ack == shown).map(|f| &f.1);
        commands.into_iter().flatten().filter_map(|c| match *c {
            AwaitMotion(ticket, node) => Some((ticket, node)),
            _ => None,
        })
    }

    /// A sign-out in a `cancel` handler retires the launches before it.
    #[cfg(all(exact_native, not(exact_core_no_std)))]
    pub(super) fn collect_before_cancel(&mut self, event: exact_plan::EventKind) {
        if exact_core_plan::ANDROID_URL_BRIDGE && event == exact_plan::EventKind::Cancel {
            self.collect_host_commands(None);
        }
    }

    /// On Linux and Windows a key opens each picker that a press opens.
    pub(super) fn collect_after_key(&mut self, _listener: exact_core::SlotId) {
        #[cfg(any(exact_show_picker, not(exact_core_product)))]
        if self.calls_picker() {
            self.collect_host_commands(Some((_listener, exact_plan::EventKind::Press)));
        } else {
            #[cfg(any(
                exact_show_picker,
                all(not(exact_core_product), any(test, target_os = "ios"))
            ))]
            {
                self.window.picker = self.picker_activation(_listener);
            }
        }
    }

    /// Whether an action has called `showPicker` since the last drain. Without one, the commands
    /// stay in the session, which keeps their order.
    #[cfg(any(exact_show_picker, not(exact_core_product)))]
    pub(super) fn calls_picker(&self) -> bool {
        let commands = self.session.iter().flat_map(|s| s.commands());
        commands.into_iter().any(|(name, _)| name == "showPicker")
    }

    /// The person used the element of `slot`, so one `showPicker` can open a picker.
    #[cfg(any(exact_show_picker, not(exact_core_product)))]
    fn picker_activation(&self, slot: exact_core::SlotId) -> Option<Box<PickerActivation>> {
        if !self.admitted.used().contains_key("command.showPicker") {
            return None;
        }
        let session = self.session.as_ref()?;
        let scene = self.view.scene.snapshot();
        let number = self.view.numbers.held(slot);
        let opener = number
            .or_else(|| session.reader().number(slot))
            .and_then(|id| Some([id, scene.item(id)?.node.generation]));
        Some(Box::new(PickerActivation {
            opener: opener.unwrap_or_default(),
            time: session.now(),
            received: std::time::Instant::now(),
        }))
    }

    /// Drain host commands in order (LLP 1258.001 D3).
    pub(super) fn collect_host_commands(
        &mut self,
        input: Option<(exact_core::SlotId, exact_plan::EventKind)>,
    ) {
        let origin = input.map(|(id, _)| id);
        if const { SELECT & exact_core_plan::HOST_COMMANDS == 0 } {
            return;
        }
        let authored = self.authored_test();
        let native_share = NATIVE_SHARE && !self.admitted.links().silent_sequence();
        // The authored viewport settles element and keyed list reveals itself.
        let reveal_targets = Self::HOST_REVEALS && !authored;
        let keyed = |s: &Session<DATA, SELECT>| {
            let mut queued = s.commands().iter();
            queued.any(|(name, args)| name == "scrollIntoView" && args.len() == 7)
        };
        let covered = if reveal_targets && self.session.as_ref().is_some_and(keyed) {
            self.covered_lists()
        } else {
            Vec::new()
        };
        #[cfg(any(exact_show_picker, not(exact_core_product)))]
        let activated = match input {
            Some((
                slot,
                exact_plan::EventKind::Press
                | exact_plan::EventKind::Key
                | exact_plan::EventKind::Keycapture,
            )) => self.picker_activation(slot),
            _ => None,
        };
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let appkit = cfg!(exact_host_appkit);
        let apple = appkit || self.admitted.links().uikit_scene();
        #[cfg(any(
            exact_show_picker,
            all(not(exact_core_product), any(test, target_os = "ios"))
        ))]
        let picker = &mut self.window.picker;
        // Other hosts exercise command dispatch without keeping activation between turns.
        #[cfg(all(
            not(exact_core_product),
            not(any(exact_show_picker, test, target_os = "ios"))
        ))]
        let picker = &mut None;
        #[cfg(any(exact_show_picker, not(exact_core_product)))]
        if activated.is_some() {
            *picker = activated;
        }
        let hostless_lists = reveal_targets && session.hostless_lists();
        let drained = session.drain_command_overloads(|name, n| match name {
            #[cfg(any(exact_modal_blur, not(exact_core_product)))]
            exact_core_plan::BLUR_BEFORE_MODAL => true,
            #[cfg(all(exact_native, exact_android_frames))]
            name if exact_core_plan::frame_command(name, n) => true,
            #[cfg(all(exact_native, exact_document_commands))]
            name if exact_core_plan::document_command(name, n) => !authored,
            // The Windows form reads these in order with its field edits from the session.
            #[cfg(any(windows, not(exact_core_product)))]
            "focus" | "blur" | "hideWindow" if self.admitted.links().windows_forms() => false,
            "setScheme" | "blur" => true,
            // The test viewport moves the focus but cannot present a window or a selection.
            "focus" => n != 0 || !authored,
            "share" => native_share,
            #[cfg(exact_mac_text_export)]
            "saveFile" => n == 4,
            "selectText" => apple || authored || cfg!(exact_field_commands),
            #[cfg(any(exact_show_picker, not(exact_core_product)))]
            "showPicker" => n == 1,
            "setRangeText" => (apple || cfg!(exact_set_range_text)) && !authored,
            "format" => (apple || cfg!(exact_markdown_field)) && !authored,
            "setSelectionRange" => {
                !authored && (appkit || (apple && matches!(n, 3 | 5)) || cfg!(exact_field_commands))
            }
            "flashScrollIndicators" => apple && n == 1,
            "scrollBy" => Self::HOST_REVEALS,
            #[cfg(any(not(exact_core_product), exact_audio_reports, exact_media_seek))]
            "fastSeek" => (apple || cfg!(exact_media_seek)) && !authored && n == 2,
            #[cfg(exact_canvas_capture)]
            "captureScreenshot" => !authored && n == 3,
            #[cfg(exact_show_file)]
            "showFile" => !authored && n == 2,
            #[cfg(any(not(exact_core_product), exact_video_picture))]
            "requestPictureInPicture" | "exitPictureInPicture" => {
                (apple || cfg!(exact_video_picture))
                    && !authored
                    && n == usize::from(name.starts_with('r'))
            }
            "scrollIntoView" => reveal_targets && !(hostless_lists && n == 7),
            #[cfg(any(not(exact_core_product), exact_reveal_results))]
            name if name.starts_with(exact_plan::REVEAL_THEN) => reveal_targets,
            #[cfg(any(not(exact_core_product), exact_reveal_results))]
            name if name.starts_with(exact_plan::SELECTION_THEN) => apple && !authored,
            #[cfg(any(not(exact_core_product), exact_url_results))]
            "canOpenURL" | "openURL" if n == 2 => apple && !authored,
            #[cfg(any(not(exact_core_product), exact_restart_session))]
            "restartSession" => apple && n == 1,
            "openURL" => {
                n == 1
                    && (apple || exact_core_plan::ANDROID_URL_BRIDGE || cfg!(feature = "web-links"))
            }
            "removeAllRanges" => apple,
            #[cfg(exact_motion_transaction)]
            "motion" => n == 1,
            #[cfg(exact_motion_results)]
            name if name.starts_with(exact_plan::MOTION_THEN) => !authored,
            "close" => n == 0 && appkit,
            // Keep its place among the commands that show the window.
            "hideWindow" if cfg!(feature = "kept-window") => true,
            "requestFullscreen" => n == 0 && (appkit || cfg!(feature = "full-screen")),
            "exitFullscreen" if cfg!(feature = "full-screen") => true,
            _ => appkit && exact_core_plan::appkit_command(name),
        });
        let session_id = self.view.scene.session();
        let scope = match origin {
            Some(slot) if !drained.is_empty() => row_scope(session.core(), slot),
            _ => Vec::new(),
        };
        // Whether the command before this one is a reveal that the host will carry out.
        #[cfg(any(not(exact_core_product), exact_reveal_results))]
        let mut reveals = false;
        // Whether it is a selection.
        #[cfg(any(not(exact_core_product), exact_reveal_results))]
        let mut selects = false;
        for (name, args) in drained {
            #[cfg(any(not(exact_core_product), exact_reveal_results))]
            {
                let revealed = core::mem::take(&mut reveals);
                let selected = core::mem::take(&mut selects);
                if let Some(ticket) = reveal_results::ticket(&name, &args) {
                    // The host learns the ticket before the scroll begins.
                    let pending = &mut self.window.pending_host_commands;
                    let at = pending.len() - usize::from(revealed);
                    if let Some(Reveal(RevealTarget::Row(row), _)) = pending.get(at) {
                        session.aim_reveal(ticket, Some(*row));
                    }
                    let target = if revealed {
                        TicketTarget::Shown
                    } else {
                        TicketTarget::Missing
                    };
                    pending.insert(at, RevealTicket(ticket, target));
                    continue;
                }
                if let Some(ticket) = reveal_results::selection_ticket(&name, &args) {
                    let pending = &mut self.window.pending_host_commands;
                    // The arguments named no range. The host answers for a field that is not there.
                    if !selected {
                        let none = crate::TextRange::new([0; 2], RangeMode::None);
                        pending.push(TextRange(ElementName::default(), Box::new(none)));
                    }
                    if let Some(TextRange(_, range)) = pending.last_mut() {
                        range.ticket = ticket;
                    }
                    continue;
                }
            }
            let command = match (name.as_str(), args.as_slice()) {
                #[cfg(any(exact_show_picker, not(exact_core_product)))]
                ("showPicker", [id]) => {
                    let Some(id) = id.as_str() else { continue };
                    // A timer advances session time. Idle turns may leave that clock stopped.
                    let Some(activation) = picker.as_ref().filter(|a| {
                        session.now() - a.time < 5000.
                            && a.received.elapsed() < std::time::Duration::from_secs(5)
                    }) else {
                        #[cfg(any(
                            exact_ios_development,
                            all(target_vendor = "apple", exact_core_dynamic)
                        ))]
                        eprintln!("showPicker({id:?}) needs an unused press, key or menu choice in the last five seconds.");
                        continue;
                    };
                    ShowPicker {
                        id: ElementName::new(id, &scope),
                        opener: activation.opener,
                        file_only: !matches!(input, Some((_, exact_plan::EventKind::Press))),
                    }
                }
                #[cfg(exact_motion_results)]
                (name, args) if name.starts_with(exact_plan::MOTION_THEN) => {
                    let Some(command) = HostCommand::await_motion(args) else {
                        continue;
                    };
                    command
                }
                #[cfg(exact_mac_text_export)]
                ("saveFile", args) => {
                    let activation = core::mem::take(&mut self.window.export_activation);
                    if activation == 0 || origin.is_none() {
                        continue;
                    }
                    let Some(request) = text_export(args) else {
                        continue;
                    };
                    TextExport(activation, request)
                }
                ("share", args) if NATIVE_SHARE => {
                    let numbers = &self.view.numbers;
                    let node = origin
                        .and_then(|id| numbers.held(id).or_else(|| session.reader().number(id)));
                    Share(share(args, node))
                }
                #[cfg(exact_show_file)]
                ("showFile", [path, title]) => {
                    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
                    ShowFile(Box::new((text(path), text(title))))
                }
                #[cfg(any(not(exact_core_product), exact_video_picture))]
                ("exitPictureInPicture", []) => FloatVideo(None),
                #[cfg(any(not(exact_core_product), exact_url_results))]
                ("canOpenURL" | "openURL", [url, id]) => {
                    let (Some(url), Some(id)) = (url.as_str(), id.as_str()) else {
                        continue;
                    };
                    UrlResult {
                        id: id.into(),
                        url: url.into(),
                        query: name == "canOpenURL",
                    }
                }
                #[cfg(any(not(exact_core_product), exact_restart_session))]
                ("restartSession", [url]) => {
                    let Some(url) = url.as_str() else { continue };
                    let Ok(local) = exact_core_route::canonical_url(&self.plan, Some(url)) else {
                        continue;
                    };
                    RestartSession(local)
                }
                ("openURL", [url]) => {
                    let Some(url) = url.as_str() else { continue };
                    OpenUrl(url.to_owned())
                }
                #[cfg(all(exact_native, exact_document_commands))]
                ("postMessage", [text, id, _]) => {
                    let (Some(text), Some(id)) = (text.as_str(), id.as_str()) else {
                        continue;
                    };
                    let id = ElementName::new(id, &scope);
                    Frame(id, FrameCommand::Post(text.into()))
                }
                ("setScheme", [arg, ..]) => {
                    let Some(raw) = arg.as_str() else { continue };
                    let scheme = match raw.trim().to_ascii_lowercase().as_str() {
                        "light" => 1u8,
                        "dark" => 2u8,
                        "system" | "auto" | "" => 0u8,
                        _ => continue,
                    };
                    if let Some(app) = self.window.app.as_ref() {
                        app.set_app_scheme(session_id, scheme);
                    } else {
                        self.window.local_app_scheme = scheme;
                    }
                    SetScheme(scheme)
                }
                ("focus", []) if appkit || cfg!(feature = "kept-window") => FocusWindow,
                ("removeAllRanges", []) => RemoveAllRanges,
                #[cfg(exact_motion_transaction)]
                ("motion", [_]) => StillTransitions,
                #[cfg(any(exact_modal_blur, not(exact_core_product)))]
                (exact_core_plan::BLUR_BEFORE_MODAL, [id]) => {
                    BlurBeforeModal(id.as_str().expect("validated modal target").to_owned())
                }
                ("blur", args) if args.is_empty() || !cfg!(exact_field_commands) => Blur,
                ("hideWindow", []) => HideWindow,
                ("close", []) => CloseWindow,
                #[cfg(exact_mac_before_unload)]
                ("cancelClose", []) => CancelClose,
                #[cfg(exact_mac_relaunch)]
                (exact_core_plan::MAC_RELAUNCH, []) => Relaunch,
                ("requestFullscreen", []) => Fullscreen(true),
                ("exitFullscreen", []) => Fullscreen(false),
                (exact_core_plan::PAGE_ZOOM_COMMAND, [Value::Number(value)]) => {
                    SetPageZoom(page_zoom(*value))
                }
                ("setWindowAlwaysOnTop", [Value::Bool(on)]) => SetWindowAlwaysOnTop(*on),
                ("setWindowIgnoreMouseEvents", [Value::Bool(on)]) => {
                    SetWindowIgnoreMouseEvents(*on)
                }
                ("setWindowOpacity", [Value::Number(value), rest @ ..]) => {
                    let duration = fade_duration(rest);
                    // Refuse before rounding a value just outside the range back into it.
                    let opacity = if (0.0..=1.0).contains(value) {
                        *value as f32
                    } else {
                        f32::NAN
                    };
                    SetWindowOpacity(opacity.to_bits(), duration.to_bits())
                }
                (name, args) => {
                    let command = if Self::HOST_REVEALS && name == "scrollIntoView" {
                        // Revealing a row can move its window without a scene edit.
                        self.view.forget_frames();
                        reveal(session, args, &scope, &covered)
                    } else {
                        element_command(name, args, &scope)
                    };
                    let Some(command) = command else { continue };
                    command
                }
            };
            #[cfg(any(not(exact_core_product), exact_reveal_results))]
            {
                reveals = matches!(command, Reveal(..));
                selects = matches!(command, TextRange(..));
            }
            self.window.pending_host_commands.push(command);
        }
        #[cfg(any(not(exact_core_product), exact_text_ranges))]
        self.collect_range_commits();
        #[cfg(any(not(exact_core_product), exact_share_results))]
        self.collect_share_sends(origin);
    }

    #[cfg(any(not(exact_core_product), exact_share_results))]
    pub(super) fn collect_share_sends(&mut self, origin: Option<exact_core::SlotId>) {
        if !DATA || !NATIVE_SHARE || self.authored_test() {
            return;
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let calls = session.take_calls_to(exact_plan::SHARE_SEND);
        if calls.is_empty() {
            return;
        }
        let node = origin.and_then(|id| {
            self.view
                .numbers
                .held(id)
                .or_else(|| session.reader().number(id))
        });
        for issued in calls {
            let capability = self.capability(issued.capability);
            let ticket = capability.ticket();
            self.window
                .command_calls
                .push((exact_plan::SHARE_SEND, capability));
            let request = match Value::from_bytes(&issued.call.args) {
                Ok(Value::List(values)) => {
                    let args: Vec<_> = values
                        .iter()
                        .map(|arg| match arg {
                            Value::Option(Some(value)) => (**value).clone(),
                            _ => Value::NONE,
                        })
                        .collect();
                    share(&args, node)
                }
                _ => None,
            };
            self.window
                .pending_host_commands
                .extend([ShareTicket(ticket), Share(request)]);
        }
    }

    #[cfg(all(
        exact_native,
        any(not(exact_core_product), exact_text_ranges, exact_share_results)
    ))]
    pub(super) fn finish_command_call(
        &mut self,
        source: &str,
        ticket: u64,
        result: Result<Vec<u8>, CallFailure>,
        writes: &mut Vec<Write>,
    ) -> Verdict {
        let waiting = &mut self.window.command_calls;
        let Some(at) = waiting
            .iter()
            .position(|(name, c)| *name == source && c.ticket() == ticket)
        else {
            return Verdict::Dropped;
        };
        let (_, capability) = waiting.swap_remove(at);
        let now = self.prepare_input(None);
        let (verdict, changed) =
            self.land_reply(&capability, Some(Reply::Called(result)), now, true);
        writes.extend(changed);
        verdict
    }

    /// Answer a key of a focused list and show the row that it reached.
    #[cfg(exact_list_selection)]
    pub(super) fn move_list_selection(
        &mut self,
        list: exact_core::SlotId,
        key: u8,
        writes: &mut Vec<Write>,
    ) -> Option<Verdict> {
        let session = self.session.as_ref().expect("mounted target");
        let (kind, _) = self.view.sites.site(session.core(), list)?;
        if kind != Kind::Scroll {
            return None;
        }
        // The host can send Delete for a selection that an earlier turn has cleared.
        if let Some(deletes) = session.deletes_selection(list, key) {
            return Some(match deletes {
                true => self.deliver_action(list, exact_plan::EventKind::Delete, None, writes),
                false => Verdict::Accepted,
            });
        }
        let now = self.prepare_input(Some(list));
        let session = self.session.as_mut().expect("mounted target");
        let (changed, reached) = session.move_selection(list, key, now)?;
        if let Some(row) = reached.filter(|_| changed.is_ok()) {
            self.view.forget_frames();
            if let Ok(Some(row)) = session.reveal_position(list, row) {
                let nearest = RevealPosition::Align {
                    block: 3,
                    inline: 3,
                    smooth: false,
                };
                let reveal = Reveal(RevealTarget::Row(row), nearest);
                self.window.pending_host_commands.push(reveal);
            }
        }
        Some(self.finish_input(list, exact_plan::EventKind::Change, None, changed, writes))
    }

    /// UIKit can apply the current snapshot at rest before taking another.
    /// AppKit instead needs the pending end to answer it at the clip's offset.
    pub(super) fn prepare_host_commands(&mut self) {
        self.collect_host_commands(None);
        if const { !Self::HOST_REVEALS || SELECT & exact_core_plan::WINDOWS == 0 }
            || cfg!(exact_android_canvas)
        {
            return;
        }
        // The last reveal decides where the clips rest.
        let (mut lists, mut last) = (None, None);
        for command in &self.window.pending_host_commands {
            let Reveal(target, position) = command else {
                continue;
            };
            let RevealTarget::Element(id) = target else {
                last = None;
                continue;
            };
            if !*lists.get_or_insert_with(|| {
                self.session
                    .as_ref()
                    .is_some_and(|s| !s.virtualized_list_slots().is_empty())
            }) {
                continue;
            }
            let Some(CommandTarget { slot, .. }) = self.named(id) else {
                continue;
            };
            #[cfg(all(exact_native, target_os = "ios"))]
            if let (true, Some(_), Some(session)) = (
                exact_core_plan::PLACES,
                self.view.places_lists,
                self.session.as_mut(),
            ) {
                session.reveal_list_ancestors(slot);
            }
            last = Some((slot, *position));
        }
        if let (
            Some((
                slot,
                RevealPosition::Align {
                    block,
                    inline,
                    smooth,
                },
            )),
            Some(session),
        ) = (last, self.session.as_mut())
        {
            let align = [block, inline]
                .map(|edge| ["start", "center", "end", "nearest"][usize::from(edge)]);
            // If the list refuses the rows it needs there, the clip still moves and its report
            // asks for them again.
            let _ = session.prepare_reveal(slot, align, smooth);
        }
    }

    // Read only the target and its scroll ancestors, from the same scene as the command.
    /// Whether the inline axis of the nearest scroll container starts at the right.
    fn reveal_insets(&mut self, target: exact_core::SlotId) -> bool {
        let mut rtl = None;
        let Some(session) = self.session.as_ref() else {
            return false;
        };
        let core = session.core();
        let reader = session.reader();
        let mut current = Some(target);
        while let Some(slot) = current {
            let Some(layout) = core.layout_output(slot) else {
                break;
            };
            current = layout.parent;
            let margin = slot == target;
            if !margin && !matches!(self.view.sites.site(core, slot), Some((Kind::Scroll, _))) {
                continue;
            }
            if !margin && rtl.is_none() {
                rtl = Some(layout.direction() == exact_core_plan::Direction::Rtl);
            }
            let edges = if margin {
                session.reveal_margin(slot)
            } else {
                exact_core_plan::native_tables::scroll_edges(core, slot, false)
            };
            if edges != [0; 4] {
                if let Some(node) = self.view.numbers.held(slot).or_else(|| reader.number(slot)) {
                    self.window
                        .resolved_host_commands
                        .push(RevealInsets(node, edges));
                }
            }
        }
        rtl == Some(true)
    }

    /// A picture carries only the mounted node and its generation. The host owns the pixels.
    pub fn take_clipboard_items(&mut self, mut write: impl FnMut(Option<&str>, u32, u32)) {
        if cfg!(all(exact_core_product, not(exact_copy_image))) {
            return self.take_clipboard_writes(|text| write(Some(text), 0, 0));
        }
        let Some(session) = self.session.as_mut() else {
            return;
        };
        let plan = &self.plan;
        let image =
            |name: &str| name == exact_core_plan::COPY_IMAGE && plan.module_named(name).is_none();
        let copy = |name: &str| image(name) || exact_core_plan::clipboard_command(plan, name);
        for (name, args) in session.drain_matching_commands(copy) {
            if image(&name) {
                let [value] = args.as_slice() else { continue };
                let Some(id) = value.as_str().and_then(|s| s.strip_prefix('#')) else {
                    continue;
                };
                if let Some(target) = self.command_target(id, &[]).filter(|t| t.unique) {
                    if let Some(generation) = self.slot_generation(target.slot) {
                        write(None, target.node, generation);
                    }
                }
            } else if let Some(text) = crate::data::clipboard_text(plan, &name, &args) {
                write(Some(text), 0, 0);
            }
        }
    }

    /// Resolve pending host commands (`focus("id")` against post-projection `id -> node` map)
    /// in exact authored order (`LLP 1258.001` D3).
    pub(super) fn resolve_host_commands(&mut self) {
        if const { SELECT & exact_core_plan::HOST_COMMANDS == 0 } {
            return;
        }
        self.collect_host_commands(None);
        // A command can name a row that the host does not have yet.
        #[cfg(exact_later_rows)]
        if self.view.scene.waits() && !self.window.pending_host_commands.is_empty() {
            return self.view.scene.hurry();
        }
        let pending = core::mem::take(&mut self.window.pending_host_commands);
        #[cfg(exact_motion_results)]
        let mut motions = Vec::new();
        #[cfg(any(not(exact_core_product), exact_reveal_results))]
        let mut ticket = None;
        #[cfg(any(exact_show_picker, not(exact_core_product)))]
        let mut opened_picker = false;
        for cmd in pending {
            // The next projection can mount or disable a control, and one press opens one picker.
            #[cfg(any(exact_show_picker, not(exact_core_product)))]
            if matches!(cmd, ShowPicker { .. }) && self.view.status.dirty() {
                self.window.pending_host_commands.push(cmd);
                continue;
            }
            // So can it start the motion.
            #[cfg(feature = "motion-results")]
            if matches!(cmd, AwaitMotion(..)) && self.view.status.dirty() {
                self.window.pending_host_commands.push(cmd);
                continue;
            }
            let target = |id: &str| self.command_target(id, &[]);
            let node = |name: &ElementName| self.named(name).map(|t| t.node);
            let command = match cmd {
                Focus(id) => node(&id).map(Focus),
                #[cfg(all(exact_native, exact_choice_keys))]
                ChoiceFocus(node) => Some(ChoiceFocus(node)),
                #[cfg(all(exact_native, any(exact_android_frames, exact_document_commands)))]
                Frame(id, command) => match &command {
                    #[cfg(exact_android_frames)]
                    FrameCommand::Reply(..) => id.id.parse().ok().filter(|&n| {
                        let scene = self.view.scene.snapshot();
                        scene.row::<exact_scene::WebViewSource>(n).is_some()
                    }),
                    _ => node(&id),
                }
                .map(|n| Frame(n, command)),
                #[cfg(exact_field_commands)]
                BlurField(id) => node(&id).map(BlurField),
                SelectText(id) => node(&id).map(SelectText),
                #[cfg(any(exact_show_picker, not(exact_core_product)))]
                ShowPicker {
                    id,
                    opener,
                    file_only,
                } => {
                    use exact_scene::Kind;
                    if opened_picker {
                        continue;
                    }
                    let found = node(&id).filter(|&n| {
                        let scene = self.view.scene.snapshot();
                        let Some(item) = scene.item(n) else {
                            return false;
                        };
                        if scene.inert(n) || item.node.flags & exact_scene::flag::DISABLED != 0 {
                            return false;
                        }
                        let kind = item.node.kind;
                        // AppKit has a panel for files alone.
                        kind == Kind::File as u32
                            || !file_only
                                && !cfg!(exact_host_appkit)
                                && [
                                    Kind::Date,
                                    Kind::Time,
                                    Kind::DateTimeLocal,
                                    Kind::Color,
                                    Kind::Select,
                                ]
                                .iter()
                                .any(|k| kind == *k as u32)
                    });
                    #[cfg(any(
                        exact_ios_development,
                        all(target_vendor = "apple", exact_core_dynamic)
                    ))]
                    if found.is_none() {
                        eprintln!(
                            "showPicker({:?}) found no eligible picker with that id.",
                            id.id
                        );
                    }
                    // A computed id can miss. Spend the activation only after projection.
                    let Some(id) = found else { continue };
                    opened_picker = true;
                    #[cfg(any(
                        exact_show_picker,
                        all(not(exact_core_product), any(test, target_os = "ios"))
                    ))]
                    self.window.picker.take_if(|a| a.opener == opener);
                    Some(ShowPicker {
                        id,
                        opener,
                        file_only,
                    })
                }
                RemoveAllRanges => Some(RemoveAllRanges),
                TextRange(id, mut range) => {
                    let scene = self.view.scene.snapshot();
                    let found = node(&id).and_then(|n| Some((n, scene.item(n)?.node.generation)));
                    // No node has the number 0, so the host finds no field and says so.
                    let found = found.or((range.ticket() != 0).then_some((0, 0)));
                    found.map(|(n, generation)| {
                        range.generation = generation;
                        range.revision = scene.header.revision;
                        TextRange(n, range)
                    })
                }
                #[cfg(any(not(exact_core_product), exact_text_ranges))]
                CommitRange(commit) => Some(CommitRange(commit)),
                ReplaceText(id, edit) => node(&id).map(|n| ReplaceText(n, edit)),
                // No node has the number 0, so the host finds no field and says so.
                Format(id, words) => Some(Format(node(&id).unwrap_or(0), words)),
                #[cfg(any(exact_page_scroll, not(exact_core_product)))]
                ScrollBy(id, delta) if id.id.is_empty() => {
                    // The incremental publisher settles pending changes on each snapshot read.
                    // Finish the lookup's borrow before reading the scene again.
                    let mut pages = self.document_scrollers().into_iter();
                    let scene = self.view.scene.snapshot();
                    let page = pages.rfind(|&n| !scene.inert(n));
                    #[cfg(any(test, exact_names_issuers, exact_android_diagnostics))]
                    if page.is_none() {
                        self.log.no_page = true;
                    }
                    page.map(|n| ScrollBy(n, delta))
                }
                FlashScrollIndicators(id) => node(&id).map(FlashScrollIndicators),
                ScrollBy(id, delta) => node(&id).map(|n| ScrollBy(n, delta)),
                #[cfg(any(not(exact_core_product), exact_audio_reports, exact_media_seek))]
                SeekMedia(id, second) => node(&id).map(|n| SeekMedia(n, second)),
                #[cfg(any(not(exact_core_product), exact_canvas_capture))]
                CaptureCanvas(id, mut capture) => self.named(&id).and_then(|t| {
                    capture.surface = self.canvas_surface(t.slot)?;
                    Some(CaptureCanvas(t.node, capture))
                }),
                #[cfg(any(not(exact_core_product), exact_video_picture))]
                FloatVideo(None) => Some(FloatVideo(None)),
                #[cfg(any(not(exact_core_product), exact_video_picture))]
                FloatVideo(Some(id)) => target(&id)
                    .filter(|t| t.unique)
                    .map(|t| FloatVideo(Some(t.node))),
                RevealInsets(..) => {
                    unreachable!("insets resolve after projection")
                }
                #[cfg(any(not(exact_core_product), exact_reveal_results))]
                RevealTicket(n, TicketTarget::Missing) => {
                    Some(RevealTicket(n, TicketTarget::Missing))
                }
                #[cfg(any(not(exact_core_product), exact_reveal_results))]
                RevealTicket(n, _) => {
                    ticket = Some(n);
                    None
                }
                Reveal(destination, position) => {
                    let node = match destination {
                        RevealTarget::Element(id) => {
                            let found = self.named(&id).map(|t| (t.node, t.slot));
                            #[cfg(any(test, all(target_vendor = "apple", exact_core_dynamic)))]
                            if found.is_none_or(|t| self.view.scene.snapshot().inert(t.0)) {
                                self.window.missed_reveal = Some(id.id);
                            }
                            found
                        }
                        #[cfg(all(exact_native, exact_choice_keys))]
                        RevealTarget::Choice(slot) => {
                            let Some(session) = self.session.as_ref() else {
                                continue;
                            };
                            let reader = session.reader();
                            if let Some(node) =
                                reader.number(slot).filter(|_| reader.get(slot).is_some())
                            {
                                let commands = &mut self.window.resolved_host_commands;
                                commands.push(Reveal(node, position));
                                commands.push(ChoiceFocus(node));
                            }
                            continue;
                        }
                        RevealTarget::Row(slot) => self.session.as_ref().and_then(|s| {
                            let reader = s.reader();
                            reader.get(slot)?;
                            let numbers = &self.view.numbers;
                            let node = numbers.held(slot).or_else(|| reader.number(slot))?;
                            Some((node, slot))
                        }),
                    };
                    #[cfg(any(not(exact_core_product), exact_reveal_results))]
                    if let Some(ticket) = ticket.take() {
                        let mut found = TicketTarget::Missing;
                        if node.is_some() {
                            found = TicketTarget::Shown;
                            let session = self.session.as_mut().expect("open session");
                            session.aim_reveal(ticket, None);
                        }
                        let commands = &mut self.window.resolved_host_commands;
                        commands.push(RevealTicket(ticket, found));
                    }
                    let Some((node, slot)) = node else { continue };
                    let mut position = position;
                    if let RevealPosition::Align { inline, .. } = &mut position {
                        // Hosts align the left edge at the start.
                        if self.reveal_insets(slot) && *inline != 3 {
                            *inline = 2 - *inline;
                        }
                    }
                    Some(Reveal(node, position))
                }
                #[cfg(any(not(exact_core_product), exact_share_results))]
                ShareTicket(ticket) => Some(ShareTicket(ticket)),
                Share(request) => Some(Share(request.and_then(|r| {
                    let only = |id: &String| target(id).filter(|t| t.unique).map(|t| t.node);
                    let pictures = r.pictures.iter().map(only).collect::<Option<Vec<_>>>()?;
                    Some(Box::new(ShareRequest {
                        origin: r.origin,
                        title: r.title,
                        text: r.text,
                        url: r.url,
                        pictures,
                        #[cfg(any(test, exact_share_files))]
                        paths: r.paths,
                        #[cfg(any(not(exact_core_product), exact_share_html))]
                        html: r.html,
                        #[cfg(any(not(exact_core_product), exact_share_preview))]
                        preview: match &r.preview {
                            Some(id) => Some(only(id)?),
                            None => None,
                        },
                    }))
                }))),
                #[cfg(any(not(exact_core_product), exact_restart_session))]
                RestartSession(url) => Some(RestartSession(url)),
                OpenUrl(url) => Some(OpenUrl(url)),
                #[cfg(any(not(exact_core_product), exact_url_results))]
                UrlResult { id, url, query } => {
                    target(&id).filter(|t| t.unique).map(|t| UrlResult {
                        id: t.node,
                        url,
                        query,
                    })
                }
                #[cfg(exact_show_file)]
                ShowFile(file) => Some(ShowFile(file)),
                #[cfg(exact_mac_text_export)]
                TextExport(token, request) => Some(TextExport(token, request)),
                SetScheme(s) => Some(SetScheme(s)),
                Blur => Some(Blur),
                #[cfg(any(exact_modal_blur, not(exact_core_product)))]
                BlurBeforeModal(id) => {
                    Some(target(&id).map(|t| t.node).map_or(Blur, BlurBeforeModal))
                }
                FocusWindow => Some(FocusWindow),
                HideWindow => Some(HideWindow),
                CloseWindow => Some(CloseWindow),
                CancelClose => Some(CancelClose),
                #[cfg(exact_mac_relaunch)]
                Relaunch => Some(Relaunch),
                SetPageZoom(bits) => Some(SetPageZoom(bits)),
                SetWindowOpacity(bits, ms) => Some(SetWindowOpacity(bits, ms)),
                SetWindowAlwaysOnTop(on) => Some(SetWindowAlwaysOnTop(on)),
                SetWindowIgnoreMouseEvents(on) => Some(SetWindowIgnoreMouseEvents(on)),
                Fullscreen(on) => Some(Fullscreen(on)),
                #[cfg(exact_motion_transaction)]
                StillTransitions => (!cfg!(exact_apple_motion)).then_some(StillTransitions),
                // A build without the results creates none.
                #[cfg(not(any(exact_core_product, exact_motion_results)))]
                AwaitMotion(..) => None,
                #[cfg(exact_motion_results)]
                AwaitMotion(ticket, id) => {
                    let node = match target(&id) {
                        Some(t) if t.unique => t.node,
                        Some(_) => 0,
                        None => self.departed(&id).unwrap_or(0),
                    };
                    motions.push((ticket, node, id));
                    // The feature's host asks with `take_awaited_motions`. A native one does not.
                    cfg!(any(exact_native, not(feature = "motion-results")))
                        .then_some(AwaitMotion(ticket, node))
                }
            };
            self.window.resolved_host_commands.extend(command);
        }
        #[cfg(exact_motion_results)]
        self.await_motions(motions);
    }
}

#[cfg(test)]
mod tests;
