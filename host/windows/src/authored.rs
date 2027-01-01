//! What an authored test can send and what the presented frame acknowledges.
use crate::{Display, Input, Message, Sources};
use display::host::TerminalNodeMeta;
use exact_scene::Kind;

pub(super) fn displays(
    read: impl FnOnce(&str) -> Option<String>,
    system: impl FnOnce() -> [i32; 4],
) -> [i32; 4] {
    read("EXACT_TEST_DESKTOP_BOUNDS")
        .and_then(|value| serde_json::from_str(&value).ok())
        .unwrap_or_else(system)
}

#[test]
fn overlay_uses_the_fixture_in_place_of_the_system_desktop() {
    let read = |key: &str| match key {
        "EXACT_TEST_DESKTOP" => Some("ExactTest-private".into()),
        "EXACT_TEST_DESKTOP_BOUNDS" => Some("[-720,0,1440,900]".into()),
        _ => None,
    };
    let system = || [0, 0, 1920, 1080];
    assert_eq!(displays(read, system), [-720, 0, 1440, 900]);
    assert_eq!(displays(|_| None, system), system());
}

/// Both presenters answer in physical client pixels, in RGB order.
fn crop(
    request: &[u8],
    (width, height): (u32, u32),
    pixel: impl Fn(usize) -> [u8; 3],
) -> Option<Vec<u8>> {
    let [x, y, w, h]: [u32; 4] = serde_json::from_slice(request).ok()?;
    if x.checked_add(w)? > width || y.checked_add(h)? > height {
        return None;
    }
    let mut rgb = Vec::with_capacity(w as usize * h as usize * 3);
    for row in y..y + h {
        let start = row as usize * width as usize + x as usize;
        rgb.extend((start..start + w as usize).flat_map(&pixel));
    }
    Some(rgb)
}

/// A frame stretched at presentation has no one-to-one mapping to the window.
pub(super) fn overlay_crop(
    request: &[u8],
    shown: (u32, u32),
    frame: &crate::Frame,
) -> Option<Vec<u8>> {
    if (frame.width, frame.height) != shown
        || frame.pixels.len() != shown.0 as usize * shown.1 as usize
    {
        return None;
    }
    crop(request, shown, |at| {
        let [_, r, g, b] = frame.pixels[at].to_be_bytes();
        [r, g, b]
    })
}

#[cfg(any(feature = "uniform", test))]
pub(super) fn uniform_crop(
    request: &[u8],
    shown: (u32, u32),
    width: u32,
    rgba: &[u8],
) -> Option<Vec<u8>> {
    if width != shown.0 || rgba.len() != width as usize * shown.1 as usize * 4 {
        return None;
    }
    crop(request, shown, |at| {
        let i = at * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2]]
    })
}

#[test]
fn the_uniform_picture_must_fit_the_held_window() {
    let rgba = [1, 2, 3, 255, 4, 5, 6, 255];
    let read = |size, width| uniform_crop(b"[1,0,1,1]", size, width, &rgba);
    assert_eq!(read((2, 1), 2).unwrap(), [4, 5, 6]);
    assert!(read((2, 1), 1).is_none());
    assert!(read((2, 2), 2).is_none());
}

#[test]
fn a_held_overlay_reads_both_sides_of_the_join() {
    let shown = (1440, 900);
    let mut frame = crate::Frame::new(shown.0, shown.1, 0xff);
    frame.pixels[106 * 1440 + 606] = 0xff808080;
    frame.pixels[218 * 1440 + 719] = 0xff717171;
    frame.pixels[218 * 1440 + 720] = 0xff959595;
    frame.pixels[219 * 1440 + 720] = 0xff123456;
    assert_eq!(
        overlay_crop(b"[606,106,1,1]", shown, &frame).unwrap(),
        [128; 3]
    );
    let join = b"[719,218,2,2]";
    assert_eq!(
        overlay_crop(join, shown, &frame).unwrap(),
        [113, 113, 113, 149, 149, 149, 0, 0, 0, 0x12, 0x34, 0x56]
    );
    assert!(overlay_crop(join, (1152, 720), &frame).is_none());
    assert!(overlay_crop(b"[1439,0,2,1]", shown, &frame).is_none());
    frame.pixels.clear();
    assert!(overlay_crop(join, shown, &frame).is_none());
}

/// Moving the page turns a release into a lift. A lift ends a drag but cannot activate a tap.
pub(super) fn observe<C: Sources>(
    display: &Display<C>,
    message: &Message,
    delivered: usize,
    dragging: &mut bool,
) -> Result<usize, &'static str> {
    match message.input {
        Input::Down(..) | Input::Up(..) => *dragging = false,
        Input::MouseUp(..) => (),
        #[cfg(feature = "pointers")]
        Input::MouseDown(..) => *dragging = false,
        #[cfg(feature = "pointers")]
        Input::MouseMove(_, _, _, crate::Button::Down | crate::Button::Dragged) => *dragging = true,
        _ => return Ok(delivered),
    }
    match display
        .view
        .accept_for::<C>(message)
        .ok_or("The pointer message belongs to an earlier window or target.")?
    {
        Input::Cancel => Err("The layout changed before the pointer press reached the page."),
        #[cfg(feature = "pointers")]
        Input::Lift(..) if !*dragging => Err("The layout changed before the tap was released."),
        _ => Ok(delivered + 1),
    }
}

/// Window-thread facts, sampled before dispatch can move the keyboard or end a draft.
#[derive(Default, Clone, Copy)]
pub(crate) struct Native {
    pub active: Option<bool>,
    pub keyboard: &'static str,
    pub focused_editor: Option<u32>,
    pub captured: bool,
    pub menu: bool,
    pub composing: bool,
    pub limit: Option<u32>,
}

/// A native draft can be busy even while the page presents an enabled field.
#[cfg(feature = "forms")]
#[derive(Default)]
pub(super) struct Edit {
    pub private: bool,
    pub focused: bool,
    pub read_only: bool,
    pub composing: bool,
    pub pending: bool,
    pub writable: bool,
}

#[cfg(feature = "forms")]
impl Edit {
    pub fn replacement_failure(end: u32, append: bool, text: &str, limit: u32) -> &'static str {
        let units = text.encode_utf16().count() + if append { end as usize } else { 0 };
        // An app can lower maxlength while a longer value is still on screen.
        if units > limit.max(end) as usize {
            "The edit exceeds the native editing limit. Use shorter text."
        } else {
            "The native draft changed or became unavailable during replacement."
        }
    }

    pub fn check(self) -> Result<(), &'static str> {
        if self.private {
            Err("The editor is private.")
        } else if !self.focused {
            Err("The native editor lacks keyboard focus.")
        } else if self.read_only {
            Err("The native editor is read-only.")
        } else if self.composing {
            Err("Finish the IME draft before typing.")
        } else if self.pending {
            Err("The native editor still has edits to send.")
        } else if !self.writable {
            Err("The text service has locked the draft.")
        } else {
            Ok(())
        }
    }
}

fn name<C: Sources>(host: &crate::Host<C>, node: u32) -> String {
    let scene = host.snapshot();
    let meta = &host.companion().nodes;
    if std::iter::successors(Some(node), |&n| scene.parent(n)).any(|n| {
        meta.get(&n).is_some_and(|m| m.secure)
            || scene
                .item(n)
                .is_some_and(|i| Kind::of(i.node.kind) == Some(Kind::WebView))
    }) {
        return "private".into();
    }
    match meta.get(&node).and_then(|m| m.test_id.as_deref()) {
        Some(id) => format!("{:?}", format!("{id:.80}")),
        None => format!("node {node}"),
    }
}

pub(super) fn state<C: Sources>(host: &crate::Host<C>, active: Option<bool>) -> serde_json::Value {
    serde_json::json!({
        "focus": host.focus().map_or_else(|| "none".into(), |n| name(host, n)),
        "revision": host.snapshot().header.revision,
        "active": active,
    })
}

/// Keep the first refusal, including the page before a later presentation can replace it.
pub(super) fn refusal<C: Sources>(
    display: &Display<C>,
    target: Option<u32>,
    native: Native,
    reason: &str,
) -> serde_json::Value {
    let host = &display.host;
    let mut reason = reason.to_owned();
    if let Some(node) = target {
        let id = name(host, node);
        if id == "private" {
            reason.push_str(" The target is private.");
        } else if let Some(item) = host.snapshot().item(node) {
            let grid = display::frame::Grid::new(host.size(), display.view.shown);
            let shown = host.presented().is_some_and(|frame| {
                frame
                    .places
                    .iter()
                    .any(|p| p.node == node && !grid.rect(p.rect.intersect(p.clip)).is_empty())
            });
            let enabled = !disabled(host, node);
            let focused = host.focus() == Some(node);
            reason.push_str(&format!(
                " Target {id} is mounted, shown={shown}, enabled={enabled}, focused={focused}."
            ));
            if Kind::of(item.node.kind) == Some(Kind::Field) {
                let prefs = host
                    .companion()
                    .nodes
                    .get(&node)
                    .and_then(|m| m.preferences.as_ref());
                if prefs.is_some_and(|p| p.read_only) {
                    reason.push_str(" The field is read-only.");
                }
                match prefs.and_then(|p| p.max_length) {
                    Some(n) => reason.push_str(&format!(" maxlength={n} UTF-16 units.")),
                    None => reason.push_str(" No authored maxlength."),
                }
                if let Some(n) = native.limit {
                    reason.push_str(&format!(" The native editing limit is {n} UTF-16 units."));
                }
            }
        } else {
            reason.push_str(" The target is no longer mounted.");
        }
    }
    let keyboard = native
        .focused_editor
        .map_or_else(|| native.keyboard.to_owned(), |n| name(host, n));
    let menu = native.menu || host.view().menus.is_some_and(|m| !m.stack.is_empty());
    let dialog = host.dialog_openings().next().is_some();
    let composing = native.composing;
    #[cfg(feature = "surfaces")]
    let composing = composing || display.view.surfaces.composing();
    let captured = native.captured;
    reason.push_str(&format!(" Keyboard focus is {keyboard}. Pointer captured={captured}, menu open={menu}, dialog open={dialog}, IME draft={composing}."));
    serde_json::json!({"reason": reason, "state": state(host, native.active)})
}

pub(super) fn page<C: Sources>(
    host: &crate::Host<C>,
    physical: (u32, u32),
    covers: &[(&str, [i32; 4])],
    visible: bool,
    minimized: bool,
    changes: &[[u32; 3]],
) -> serde_json::Value {
    let scene = host.snapshot();
    let grid = display::frame::Grid::new(host.size(), physical);
    let mut painted = false;
    let mut texts = Vec::new();
    let mut sampled = Vec::new();
    for place in &host.presented().unwrap().places {
        let shown = place.rect.intersect(place.clip);
        if grid.rect(shown).is_empty() {
            continue;
        }
        painted = true;
        let node = place.node;
        let Some((_, text)) = scene.row::<exact_scene::Text>(node) else {
            continue;
        };
        // Read only this box's own text. A subtree can include a password or a clipped child.
        if text.trim().is_empty()
            || sampled.contains(&node)
            || scene.navigation_covered(node)
            || std::iter::successors(Some(node), |&n| scene.parent(n)).any(|n| {
                host.hides(n)
                    || host.companion().nodes.get(&n).is_some_and(|m| m.secure)
                    || scene
                        .item(n)
                        .is_some_and(|i| Kind::of(i.node.kind) == Some(Kind::Field))
            })
            || covers.iter().any(|(kind, [l, t, r, b])| {
                // A canvas that ended shows nothing, and the page can say so over it.
                *kind != "ended"
                    && shown.x < *r
                    && shown.y < *b
                    && shown.x + shown.w > *l
                    && shown.y + shown.h > *t
            })
        {
            continue;
        }
        sampled.push(node);
        let mut chars = text.trim().chars();
        let mut sample: String = chars.by_ref().take(60).collect();
        if chars.next().is_some() {
            sample.push('…');
        }
        texts.push(sample);
        if texts.len() == 3 {
            break;
        }
    }
    let url = host.url();
    let route = url.split(['?', '#']).next().unwrap_or_default();
    serde_json::json!({
        "logical": host.size(), "physical": physical, "visible": visible, "minimized": minimized,
        "route": route, "changes": changes, "painted": painted, "mounted": scene.node_count(), "texts": texts
    })
}

pub(super) fn resize(current: &mut [u32; 3], changes: &mut Vec<[u32; 3]>, input: &Input) {
    let next = match *input {
        Input::Size(w, h) => [w, h, current[2]],
        Input::Resize((w, h), dpi) => [w, h, dpi],
        _ => return,
    };
    if next != *current {
        changes.push(next);
        *current = next;
    }
}

pub(super) type Missing<'a> = std::collections::BTreeMap<&'a str, &'static str>;

const MULTIPLE: &str = "no visible box for any matching element";

pub(super) fn mounted<C: Sources>(host: &crate::Host<C>) -> Missing<'_> {
    let scene = host.snapshot();
    let mut missing = Missing::new();
    for (&node, meta) in &host.companion().nodes {
        let Some(id) = meta.test_id.as_deref() else {
            continue;
        };
        if scene.item(node).is_none() {
            continue;
        }
        let hidden = std::iter::successors(Some(node), |&n| scene.parent(n))
            .any(|n| scene.display_none(n) || host.hides(n));
        missing
            .entry(id)
            .and_modify(|reason| *reason = MULTIPLE)
            .or_insert(if meta.secure {
                "private"
            } else if hidden {
                "hidden"
            } else {
                "without a painted box"
            });
    }
    missing
}

pub(super) fn fragment(missing: &mut Missing<'_>, id: &str, visible: bool, empty: bool) {
    if visible {
        missing.remove(id);
    } else if let Some(reason) = missing.get_mut(id) {
        if *reason == MULTIPLE {
            return;
        }
        *reason = if empty { "zero-sized" } else { "clipped" };
    }
}

pub(super) fn disabled<C: Sources>(host: &crate::Host<C>, node: u32) -> bool {
    !host.usable(node)
}

pub(super) fn editable(kind: Option<Kind>, flags: u32, meta: Option<&TerminalNodeMeta>) -> bool {
    let prefs = meta.and_then(|m| m.preferences.as_ref());
    match kind {
        Some(Kind::Field) => {
            flags & exact_scene::flag::EDITABLE != 0 && !prefs.is_some_and(|p| p.read_only)
        }
        Some(Kind::Canvas) => prefs
            .and_then(|p| p.input_mode.as_deref())
            .is_some_and(|m| m.eq_ignore_ascii_case("text")),
        _ => false,
    }
}

pub(super) fn key_flags(scan: u32, down: bool) -> isize {
    let extended = u32::from(scan >> 8 == 0xe0);
    let flags = if down { 0 } else { 3 << 30 };
    (1 | (scan & 255) << 16 | extended << 24 | flags) as isize
}

/// The layout reads generic modifiers. A control can also ask which side is down.
pub(super) fn key_message(state: &mut [u8; 256], vk: u16, down: bool, scan: u32) -> (u32, isize) {
    use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
    let value = if down { 0x80 } else { 0 };
    state[usize::from(vk)] = value;
    let left = match vk {
        VK_SHIFT => Some(VK_LSHIFT),
        VK_CONTROL => Some(VK_LCONTROL),
        VK_MENU => Some(VK_LMENU),
        _ => None,
    };
    if let Some(key) = left {
        state[usize::from(key)] = value;
    }
    let held = |key: u16| state[usize::from(key)] & 0x80 != 0;
    let alt = (vk == VK_MENU || held(VK_MENU)) && !held(VK_CONTROL);
    let message = match (alt || vk == VK_F10, down) {
        (true, true) => WM_SYSKEYDOWN,
        (true, false) => WM_SYSKEYUP,
        (false, true) => WM_KEYDOWN,
        (false, false) => WM_KEYUP,
    };
    (
        message,
        key_flags(scan, down) | (isize::from(alt && held(VK_MENU)) << 29),
    )
}

#[cfg(all(test, feature = "pointers"))]
mod tests {
    use super::*;
    use crate::{Button, Held};

    #[test]
    fn a_dpi_change_can_have_the_same_extent() {
        let mut current = [800, 600, 96];
        let mut changes = Vec::new();
        for input in [
            Input::Resize((800, 600), 120),
            Input::Resize((800, 600), 120),
            Input::Size(0, 0),
            Input::Resize((800, 600), 120),
        ] {
            resize(&mut current, &mut changes, &input);
        }
        assert_eq!(changes, [[800, 600, 120], [0, 0, 120], [800, 600, 120]]);
    }

    #[test]
    fn presented_page_omits_passwords_and_covered_words() {
        let plan = contract::compile(
            r#"component App:
  state passphrase = "secret"
  action edit(value: string):
    passphrase = value
  view:
    column:
      text "Editor"
      input type="password" testId="pass" value=passphrase input=edit aria-label="Passphrase" height=38
      text "First"
      text "Second"
      text "Third"
"#,
        )
        .unwrap();
        let mut host: crate::Host =
            crate::Host::boot(plan, "/", (), Default::default(), (400, 320)).unwrap();
        host.keep_places(true);
        host.frame().unwrap();
        assert_eq!(mounted(&host)["pass"], "private");
        let facts = page(&host, (500, 400), &[], true, false, &[]);
        assert_eq!(
            facts["texts"],
            serde_json::json!(["Editor", "First", "Second"])
        );
        assert_eq!(facts["logical"], serde_json::json!([400, 320]));
        assert!(!facts.to_string().contains("secret"));
        let covered = page(
            &host,
            (500, 400),
            &[("password", [0, 0, 400, 320])],
            true,
            false,
            &[],
        );
        assert_eq!(covered["texts"], serde_json::json!([]));
        assert_eq!(covered["painted"], true);
    }

    #[test]
    fn hidden_parent_explains_a_missing_child() {
        let plan = contract::compile(
            r#"component App:
  view:
    column display="none":
      button "Stage" testId="stage"
"#,
        )
        .unwrap();
        let mut page = Display::boot(plan, (100, 100), 96).unwrap();
        page.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
        assert_eq!(mounted(&page.host)["stage"], "hidden");
    }

    #[test]
    fn duplicate_targets_have_a_common_reason() {
        let plan = contract::compile(
            r#"component App:
  view:
    column:
      button "One" testId="stage" display="none"
      button "Two" testId="stage"
"#,
        )
        .unwrap();
        let mut page = Display::boot(plan, (100, 100), 96).unwrap();
        page.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
        let mut missing = mounted(&page.host);
        fragment(&mut missing, "stage", false, false);
        assert_eq!(missing["stage"], "no visible box for any matching element");
        fragment(&mut missing, "stage", true, false);
        assert!(missing.is_empty());
    }

    #[test]
    fn a_clipped_fragment_cannot_hide_a_visible_link() {
        let mut missing = Missing::from([("link", "without a painted box")]);
        fragment(&mut missing, "link", true, false);
        fragment(&mut missing, "link", false, false);
        assert!(missing.is_empty());
    }

    #[test]
    fn only_a_drag_can_finish_with_a_lift_after_layout_moves() {
        let plan = contract::compile("component App:\n  view:\n    text \"Hello\"\n").unwrap();
        let mut page = Display::boot(plan, (100, 100), 96).unwrap();
        page.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
        let targets = page.targets();
        let mut dragging = false;
        let keys = Held::default();
        let down = || targets.capture(Input::MouseDown(5, 5, keys));
        let up = || targets.capture(Input::MouseUp(25, 5, keys));
        let motion = targets.capture(Input::MouseMove(25, 5, keys, Button::Dragged));
        let mut count = observe(&page, &down(), 0, &mut dragging).unwrap();
        count = observe(&page, &motion, count, &mut dragging).unwrap();
        let end = up();
        page.view.publish(true, true, true);
        assert!(matches!(page.view.accept(&end), Some(Input::Lift(..))));
        assert_eq!(observe(&page, &end, count, &mut dragging), Ok(3));
        let press = down();
        let count = observe(&page, &press, 0, &mut dragging).unwrap();
        let release = up();
        page.view.publish(true, true, true);
        assert!(observe(&page, &release, count, &mut dragging)
            .unwrap_err()
            .contains("released"));
        assert!(observe(&page, &press, 0, &mut dragging)
            .unwrap_err()
            .contains("press"));
    }

    #[test]
    fn an_inert_button_is_disabled_and_a_modal_hides_the_page_targets() {
        let plan = contract::compile(
            r#"component App:
  view:
    column:
      button "Open" commandfor="edit" command="show-modal" testId="open" width=100 height=30
      column inert=true:
        button "Behind" testId="behind" width=100 height=30
      dialog id="edit" aria-label="Edit":
        button "Close" commandfor="edit" command="close" testId="close"
"#,
        )
        .unwrap();
        let mut page = Display::boot(plan, (300, 200), 96).unwrap();
        page.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
        let open = page.host.find("open").unwrap();
        let behind = page.host.find("behind").unwrap();
        let shown = page.host.presented().unwrap();
        assert!(shown.places.iter().any(|p| p.node == behind));
        assert!(disabled(&page.host, behind));
        assert!(!disabled(&page.host, open));
        for input in [Input::Down(5, 5), Input::Up(5, 5)] {
            page.dispatch(input, |frame, _| Ok(frame)).unwrap();
        }
        let shown = page.host.presented().unwrap();
        assert!(shown.card.is_some());
        let report = refusal(&page, Some(open), Native::default(), "Cannot press.");
        assert!(
            report["reason"]
                .as_str()
                .unwrap()
                .contains("dialog open=true"),
            "{report}"
        );
        assert!(!shown.places.iter().any(|p| p.node == open));
        assert!(!disabled(&page.host, page.host.find("close").unwrap()));
    }

    #[cfg(feature = "forms")]
    #[test]
    fn the_native_editor_identifies_the_check_that_refused_the_edit() {
        let ready = || Edit {
            focused: true,
            writable: true,
            ..Default::default()
        };
        assert!(ready().check().is_ok());
        let refuses = |change: fn(&mut Edit), why: &str| {
            let mut edit = ready();
            change(&mut edit);
            assert!(edit.check().unwrap_err().contains(why));
        };
        refuses(|e| e.private = true, "private");
        refuses(|e| e.focused = false, "keyboard focus");
        refuses(|e| e.read_only = true, "read-only");
        refuses(|e| e.composing = true, "IME draft");
        refuses(|e| e.pending = true, "edits to send");
        refuses(|e| e.writable = false, "locked");

        for (end, append, text, limit, exceeds) in [
            (2, false, "Long", 3, true),
            (2, true, "𐐀", 3, true),
            (2, false, "𐐀", 3, false),
            (4, false, "Ink", 2, false),
        ] {
            let reason = Edit::replacement_failure(end, append, text, limit);
            assert_eq!(reason.contains("exceeds"), exceeds);
        }
    }

    #[cfg(feature = "forms")]
    fn fields(source: &str) -> Display<impl Sources> {
        struct Page;
        impl crate::Calls for Page {
            fn call(&mut self, source: &str, args: &[exact_plan::Value], answer: crate::Answer) {
                ().call(source, args, answer);
            }
        }
        impl Sources for Page {
            const NAMES: &'static [&'static str] = &[];
            const FORMS: bool = true;
        }
        let plan = contract::compile(source).unwrap();
        let mut page = Display::with_calls(plan, Page, (300, 200), 96, || {}).unwrap();
        page.dispatch(Input::Expose, |frame, _| Ok(frame)).unwrap();
        page
    }

    #[cfg(feature = "forms")]
    #[test]
    fn refused_field_reports_both_focus_owners_and_keeps_drafts_private() {
        let mut page = fields(
            r#"component App:
  state words = ""
  view:
    column:
      input bind=words aria-label="Words" testId="words" maxlength=2 width=100 height=30
      input value="locked" disabled=true aria-label="Code" testId="code" height=30
      input type="password" value="secret" aria-label="Passphrase" testId="sensitive" height=30
      input value="hidden" display="none" aria-label="Off" testId="off"
"#,
        );
        let words = page.host.find("words").unwrap();
        let code = page.host.find("code").unwrap();
        let private = page.host.find("sensitive").unwrap();
        let off = page.host.find("off").unwrap();
        page.host.set_focus(Some(words));
        page.dispatch(Input::Tick, |frame, _| Ok(frame)).unwrap();
        let facts = Native {
            active: Some(false),
            keyboard: "none",
            captured: true,
            menu: true,
            composing: true,
            limit: Some(2),
            ..Default::default()
        };
        let report = refusal(
            &page,
            Some(words),
            facts,
            "The native editor lacks keyboard focus.",
        );
        let why = report["reason"].as_str().unwrap();
        for fact in [
            "lacks keyboard focus",
            r#"Target "words" is mounted"#,
            "shown=true",
            "enabled=true",
            "focused=true",
            "maxlength=2",
            "limit is 2 UTF-16 units",
            "Keyboard focus is none",
            "Pointer captured=true",
            "menu open=true",
            "dialog open=false",
            "IME draft=true",
        ] {
            assert!(why.contains(fact), "{why}");
        }
        assert_eq!(report["state"]["focus"], r#""words""#);
        assert_eq!(report["state"]["active"], false);
        assert_eq!(
            report["state"]["revision"],
            page.host.snapshot().header.revision
        );
        let facts = Native {
            focused_editor: Some(words),
            ..Default::default()
        };
        for (node, state) in [
            (code, "enabled=false, focused=false"),
            (off, "shown=false"),
            (u32::MAX, "no longer mounted"),
        ] {
            let report = refusal(&page, Some(node), facts, "Cannot edit.");
            let why = report["reason"].as_str().unwrap();
            assert!(
                why.contains(state) && why.contains(r#"Keyboard focus is "words""#),
                "{why}"
            );
        }
        page.host.set_focus(Some(private));
        let facts = Native {
            focused_editor: Some(private),
            ..Default::default()
        };
        let report = refusal(&page, Some(private), facts, "Cannot edit.").to_string();
        assert!(report.contains("private"), "{report}");
        for secret in [
            "sensitive",
            "Passphrase",
            "secret",
            "maxlength",
            "locked",
            "hidden",
        ] {
            assert!(!report.contains(secret), "{report}");
        }
    }

    #[cfg(feature = "forms")]
    #[test]
    fn a_field_can_take_focus_even_when_typing_is_refused() {
        let mut page = fields(
            r#"component App:
  state words = ""
  view:
    column:
      input value=words width=100 height=30 aria-label="Words" testId="words"
      input value="Fixed" readonly=true width=100 height=30 aria-label="Code" testId="code"
"#,
        );
        for (id, y, writable) in [("words", 5, true), ("code", 35, false)] {
            let (&node, meta) = page
                .host
                .companion()
                .nodes
                .iter()
                .find(|(_, m)| m.test_id.as_deref() == Some(id))
                .unwrap();
            let row = page.host.snapshot().item(node).unwrap().node;
            assert_eq!(
                editable(Kind::of(row.kind), row.flags, Some(meta)),
                writable,
                "{id}"
            );
            for input in [
                Input::MouseDown(5, y, Held::default()),
                Input::MouseUp(5, y, Held::default()),
            ] {
                let message = page.targets().capture(input);
                page.deliver(message, |frame, _| Ok(frame)).unwrap();
            }
            let active = page.forms().active.unwrap();
            assert_eq!(page.host.focus(), Some(node));
            assert_eq!(active.face.field.node, node);
            assert_eq!(active.face.read_only, !writable);
            let report = refusal(&page, Some(node), Native::default(), "Cannot edit.");
            let reason = report["reason"].as_str().unwrap();
            assert!(reason.contains("No authored maxlength"), "{reason}");
            assert_eq!(reason.contains("read-only"), !writable);
        }
    }

    #[test]
    fn alt_chords_use_system_messages_and_control_alt_types() {
        use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
        let mut state = [0; 256];
        for (key, left) in [
            (VK_SHIFT, VK_LSHIFT),
            (VK_CONTROL, VK_LCONTROL),
            (VK_MENU, VK_LMENU),
        ] {
            for down in [true, false] {
                key_message(&mut state, key, down, 0);
                assert_eq!(state[usize::from(left)] != 0, down);
            }
        }
        let mut send = |vk, down| key_message(&mut state, vk, down, 0);
        assert_eq!(send(VK_MENU, true).0, WM_SYSKEYDOWN);
        for key in [VK_A, VK_LEFT, VK_RETURN] {
            let (message, flags) = send(key, true);
            assert_eq!(message, WM_SYSKEYDOWN);
            assert_ne!(flags & (1 << 29), 0);
            assert_eq!(send(key, false).0, WM_SYSKEYUP);
        }
        assert_eq!(send(VK_MENU, false).0, WM_SYSKEYUP);
        assert_eq!(send(VK_F10, true), (WM_SYSKEYDOWN, 1));
        assert_eq!(send(VK_F10, false).0, WM_SYSKEYUP);
        assert_eq!(send(VK_CONTROL, true).0, WM_KEYDOWN);
        assert_eq!(send(VK_MENU, true).0, WM_KEYDOWN);
        assert_eq!(send(VK_A, true), (WM_KEYDOWN, 1));
    }

    #[cfg(feature = "surfaces")]
    #[test]
    fn navigation_and_meta_keep_the_extended_scan_code() {
        for (_vk, scan, name) in [
            (36, 0xe047, "Home"),
            (38, 0xe048, "ArrowUp"),
            (33, 0xe049, "PageUp"),
            (37, 0xe04b, "ArrowLeft"),
            (39, 0xe04d, "ArrowRight"),
            (35, 0xe04f, "End"),
            (40, 0xe050, "ArrowDown"),
            (34, 0xe051, "PageDown"),
            (45, 0xe052, "Insert"),
            (46, 0xe053, "Delete"),
            (91, 0xe05b, "MetaLeft"),
        ] {
            #[cfg(windows)]
            {
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
                    MapVirtualKeyW, MAPVK_VK_TO_VSC_EX,
                };
                assert_eq!(
                    unsafe { MapVirtualKeyW(_vk, MAPVK_VK_TO_VSC_EX) },
                    scan,
                    "{name}"
                );
            }
            for down in [true, false] {
                let code = |scan| crate::surfaces::physical(key_flags(scan, down)).map(|k| k.0);
                assert_eq!(code(scan), Some(name));
                assert_ne!(code(scan & 255), Some(name));
            }
        }
    }
}
