//! LLP 1021 (Menus): HTML's `hr`, a menu's separator row, and the shape a
//! confirmation must have to present natively — refused here where it can
//! be seen, rather than at the tap on the iOS host (`MenusIOS.swift`,
//! `openConfirmation`, which logs `confirmation <id> refused: <why>`). And
//! what its shape implies of its outside (LLP 1115.000 D13.4): an alert has
//! none.

use crate::{err, LowerError, Lowerer};
use contract_syntax::{Attr, BinOp, Expr, Node, Span};
use contract_types::{Scope, Ty};
use exact_kernel_style::StyleId;

/// LLP 1253.001 D1. Spaces inside a menu title belong to that title. The answer names the menu
/// of the app's icon `dock`, the word that the hosts read (LLP 1133.023 D1).
///
/// AppKit alone hides a command until Option is held (`NSMenuItem.isAlternate`), and only the Mac
/// draws no button for `only` in a menu of the bar. The other hosts get neither word.
pub(crate) fn menu_placement(
    tag: &str,
    attr: &Attr,
    host: Option<&str>,
) -> Result<Attr, LowerError> {
    let invalid = || {
        err(
            "lower-menu-placement",
            "`-exact-menu` on a button takes one standard id or `menu(Title)`, optionally with `icon`, `separator` and `only`, or with `alternate` and `only`. Use `none` for no menu, `icon` (or `dock`) for the menu of the app's icon alone, `status`, `selection` or `selection only` alone, or `search`, optionally with `separator`, for the menu of the toolbar's search field. On iOS use `shortcut only` for a page shortcut. A link takes only `icon`",
            attr.span,
        )
    };
    let Expr::Str(value, span) = &attr.value else {
        // `menu_only` computes the placement of a selection action that comes and goes.
        return if attr.written {
            invalid()
        } else {
            Ok(attr.clone())
        };
    };
    let mut rest = value.trim();
    let link = tag == "link";
    if !(link || tag == "button") || rest.is_empty() {
        return invalid();
    }
    if !link
        && (rest == "status" || value == "shortcut only" || contract_syntax::selection_menu(value))
    {
        return Ok(attr.clone());
    }
    let mut destination = None;
    let mut icon = false;
    let mut separator = false;
    let mut alternate = false;
    let mut only = false;
    let mut words = Vec::new();
    while !rest.is_empty() {
        let end = if rest.starts_with("menu(") {
            let Some(close) = rest.find(')') else {
                return invalid();
            };
            close + 1
        } else {
            rest.find(char::is_whitespace).unwrap_or(rest.len())
        };
        let (id, tail) = rest.split_at(end);
        if !tail.is_empty() && !tail.starts_with(char::is_whitespace) {
            return invalid();
        }
        rest = tail.trim_start();
        if !matches!(id, "alternate" | "only") {
            words.push(if id == "icon" { "dock" } else { id });
        }
        match id {
            "status" if !link && contract_syntax::menu_words(value).1.contains(&"only") => return err(
                "lower-menu-placement",
                "`status` already takes the button out of the window. Use `status` alone and remove `only`",
                attr.span,
            ),
            "status" if !link => return err(
                "lower-menu-status",
                "`-exact-menu=\"status\"` stands alone because a status item takes the button's place",
                attr.span,
            ),
            "icon" | "dock" if !icon => icon = true,
            "separator" if !separator => separator = true,
            "alternate" if !alternate => alternate = true,
            "only" if !only => only = true,
            _ if destination.is_none() && (id == "search" || menu_destination(id)) => {
                destination = Some(id)
            }
            _ => return invalid(),
        }
    }
    if icon && destination == Some("search") || link && destination.is_some() {
        return invalid();
    }
    if only && matches!(destination, None | Some("none" | "search")) {
        return err(
            "lower-menu-placement",
            "`only` gives the button's place to an item in the menu bar, so name the menu as in `-exact-menu=\"view only\"`. To show the button in the window, remove `only`",
            attr.span,
        );
    }
    // Their menu bars repeat a button that the window shows.
    if only && matches!(host, Some("linux" | "windows")) {
        return err(
            "lower-menu-placement",
            "`only` takes the button out of the window on macOS alone. Remove it here, or put the button inside `if page.platform == \"macos\":`, with `page` from `exactPage()`",
            attr.span,
        );
    }
    if alternate && (separator || icon || matches!(destination, None | Some("none" | "search"))) {
        return err(
            "lower-menu-placement",
            "An alternate needs the same menu bar placement as the command above it, with no separator or Dock item. To list both commands, remove `alternate`",
            attr.span,
        );
    }
    if separator && matches!(destination, None | Some("none")) {
        return invalid();
    }
    if host == Some("macos") {
        // Last, so that a host reads them without parsing the title.
        words.extend(alternate.then_some("alternate"));
        words.extend(only.then_some("only"));
    }
    Ok(Attr {
        value: Expr::Str(words.join(" "), *span),
        ..attr.clone()
    })
}

fn menu_destination(id: &str) -> bool {
    const STANDARD: &[&str] = &[
        "about", "app", "file", "edit", "view", "go", "window", "help", "none",
    ];
    let Some(title) = id.strip_prefix("menu(").and_then(|s| s.strip_suffix(')')) else {
        return STANDARD.contains(&id);
    };
    !title.is_empty()
        && title == title.trim()
        && !title.contains('(')
        && !title.contains(char::is_control)
        && !STANDARD.iter().any(|name| name.eq_ignore_ascii_case(title))
}

/// LLP 1021 §5.3: a root's bounded opt-out from the Mac's standard items.
pub(crate) fn check_menu_remove(attrs: &[Attr], root: bool) -> Result<(), LowerError> {
    const IDS: &[&str] = &[
        "close-all",
        "autofill",
        "show-tab-bar",
        "show-all-tabs",
        "enter-full-screen",
        "minimize",
        "zoom",
        "bring-all-to-front",
        "show-previous-tab",
        "show-next-tab",
        "move-tab-to-new-window",
        "merge-all-windows",
        "back",
        "forward",
        "develop",
        "paste-and-match-style",
        "find",
        "spelling-and-grammar",
        "substitutions",
        "transformations",
        "app-help",
        "actual-size",
        "zoom-in",
        "zoom-out",
        // The host's Quit at the end of the status item's menu (LLP 1133.025 D7).
        "status-quit",
    ];
    for attr in attrs.iter().filter(|a| a.name == "-exact-menu-remove") {
        if !root
            || !matches!(&attr.value, Expr::Str(value, _) if value.split_whitespace().all(|id| IDS.contains(&id)))
        {
            return err("lower-menu-remove", format!(
                "`-exact-menu-remove` belongs to a root and takes a literal whitespace-separated list from: {}",
                IDS.join(", ")
            ), attr.span);
        }
    }
    Ok(())
}

/// Why `host` cannot press a button for this chord of a game controller.
fn gamepad(chord: &str, host: Option<&str>) -> Option<String> {
    use exact_stdlib::shortcut::GAMEPAD;
    let key = chord.rsplit('+').next()?;
    let named = key.get(..7)?.eq_ignore_ascii_case("gamepad");
    if !named {
        return None;
    }
    if !GAMEPAD.contains(&key) {
        return Some(format!(
            "does not know the controller button `{key}`. Use one of {}",
            GAMEPAD.join(", ")
        ));
    }
    if key != chord {
        return Some(format!(
            "takes `{key}` without a modifier. A controller has no Shift or Control"
        ));
    }
    let name = match host? {
        "web" | "ios" | "macos" | "linux" => return None,
        "android" => "Android",
        "windows" => "Windows",
        "tvos" => "tvOS",
        _ => "A terminal",
    };
    Some(format!(
        "cannot use `{key}` here. {name} does not press a button from a game controller. The web, iOS, macOS and Linux do. Keep `{key}` out of this build with a file for the platform (`use … by platform`)"
    ))
}

pub(crate) fn shortcut(
    value: &mut Expr,
    command: Option<&'static str>,
    host: Option<&str>,
    attrs: &[Attr],
) -> Result<(), LowerError> {
    if let Expr::Str(text, span) = value {
        for chord in text.split_whitespace() {
            let chord = chord.strip_prefix("Physical+").unwrap_or(chord);
            let why = contract_analyze::split_chord(chord, "Mod").err();
            if let Some(why) = why.or_else(|| gamepad(chord, host)) {
                return err(
                    "lower-attr-value",
                    format!("`aria-keyshortcuts` {why}"),
                    *span,
                );
            }
            if matches!(host, Some("web" | "linux"))
                && exact_stdlib::shortcut::GAMEPAD.contains(&chord)
                && attrs
                    .iter()
                    .any(|a| matches!(a.name.as_str(), "keydown" | "keyup" | "keycapture"))
            {
                return err(
                    "lower-attr-value",
                    format!("Only iOS and macOS send `keydown` and `keyup` for `{chord}`. Use `press` alone here or put the hold in a file for the platform (`use … by platform`)"),
                    *span,
                );
            }
        }
        if !matches!(host, Some("ios" | "macos")) && text.contains("Physical+") {
            *text = text.replace("Physical+", "");
        }
        if let Some(key) = command.filter(|_| text.contains("Mod+")) {
            *text = text.replace("Mod+", &format!("{key}+"));
        }
        if matches!(host, Some("ios" | "macos"))
            && text.split_whitespace().any(|c| opposite(c).is_some())
        {
            *value = Expr::Call(
                "$shortcut".into(),
                vec![Expr::Str(std::mem::take(text), *span)].into(),
                *span,
            );
        }
    }
    Ok(())
}

impl Lowerer<'_> {
    // The authored expression is already checked and on the stack. A fixed
    // explicit chord needs no program. An editable list can acquire Mod later.
    pub(crate) fn computed_shortcuts(
        &mut self,
        asm: &mut exact_plan::asm::Asm,
        value: &Expr,
        scope: &contract_types::Scope,
        mut depth: u16,
        command: &str,
    ) -> Result<(), LowerError> {
        use exact_plan::{Opcode as Op, Stdlib as F};
        if let Expr::Ident(name, _) = value {
            if let Some((contract_types::Ref::Slot(i), _)) = scope.lookup(name) {
                let slot = self.slots[i as usize];
                let plan = self.b.plan();
                if !plan.slot(slot).persist
                    && !plan.writes.iter().any(|w| w.slot == slot)
                    && matches!(&self.root.states[i as usize].expr, Expr::Str(s, _) if !s.contains("Mod"))
                {
                    return Ok(());
                }
            }
        }
        let span = value.span();
        let input = crate::next_local(&mut depth, span)?;
        let unchanged = asm.label();
        let done = asm.label();
        let mut text = |s: &str| self.b.str(s);
        asm.bind_local()
            .load_local(input)
            .str(text("Mod"))
            .call(F::Includes)
            .jump_if_false(unchanged);
        asm.load_local(input);
        // Accept the separators of split_whitespace and the web's U+FEFF.
        let spaces =
            "\t\n\x0b\x0c\r\u{85}\u{a0}\u{1680}\u{2028}\u{2029}\u{202f}\u{205f}\u{3000}\u{feff}";
        for space in spaces.chars().chain('\u{2000}'..='\u{200a}') {
            asm.str(text(&space.to_string()))
                .str(text(" "))
                .call(F::ReplaceAll);
        }
        asm.str(text(" ")).call(F::Split);
        let chord = crate::next_local(&mut depth, span)?;
        crate::next_local(&mut depth, span)?;
        let scratch = crate::next_local(&mut depth, span)?;
        let modifier = crate::next_local(&mut depth, span)?;
        crate::next_local(&mut depth, span)?;
        let filtered = asm.label();
        let invalid = asm.label();
        let plus = asm.label();
        let check = asm.label();
        asm.each_item(Op::Filter, filtered);
        for word in ["", "Mod"] {
            asm.load_local(chord)
                .str(text(word))
                .simple(Op::Ne)
                .jump_if_false(invalid);
        }
        // Slice off the key. A literal plus occupies two empty fields.
        let if_suffix = |asm: &mut exact_plan::asm::Asm, s, label| {
            asm.load_local(chord)
                .str(s)
                .call(F::EndsWith)
                .simple(Op::Not)
                .jump_if_false(label);
        };
        asm.load_local(chord)
            .str(text("+"))
            .simple(Op::Ne)
            .jump_if_false(plus);
        if_suffix(asm, text("++"), plus);
        if_suffix(asm, text("+"), invalid);
        if_suffix(asm, text("+Mod"), invalid);
        asm.number(-1.).jump(check);
        asm.place(plus).number(-2.);
        asm.place(check).bind_local();
        asm.load_local(chord).str(text("+")).call(F::Split);
        asm.number(0.)
            .load_local(scratch)
            .call(F::Slice)
            .drop_local();
        // Keep the chord if no modifier falls outside its allowed set.
        let explicit = asm.label();
        let ready = asm.label();
        asm.str(text("Alt")).str(text("Shift"));
        asm.load_local(chord)
            .str(text("Mod+"))
            .call(F::Includes)
            .jump_if_false(explicit);
        asm.str(text("Mod")).list(3).jump(ready);
        asm.place(explicit)
            .str(text("Meta"))
            .str(text("Control"))
            .list(4);
        let modifiers = asm.label();
        asm.place(ready)
            .bind_local()
            .each_item(Op::Filter, modifiers);
        asm.load_local(scratch)
            .load_local(modifier)
            .call(F::Includes)
            .simple(Op::Not);
        asm.place(modifiers)
            .drop_local()
            .call(F::IsEmpty)
            .jump(filtered);
        asm.place(invalid).bool(false);
        asm.place(filtered).str(text(" ")).call(F::Join);
        asm.str(text("Mod+"))
            .str(text(&format!("{command}+")))
            .call(F::ReplaceAll)
            .jump(done);
        asm.place(unchanged).load_local(input);
        asm.place(done).drop_local();
        Ok(())
    }
}

/// LLP 1021 §5.3.3: a root's chord for File ▸ Close Window, the one host item
/// that takes a declared chord, `close-window=chord` (one `aria-keyshortcuts`
/// chord with `Meta`, not one of the host's or the system's standard chords)
/// or `close-window=none`.
pub(crate) fn check_menu_keys(attrs: &[Attr], root: bool) -> Result<(), LowerError> {
    const IDS: &[&str] = &["close-window"];
    for attr in attrs.iter().filter(|a| a.name == "-exact-menu-keys") {
        let pairs: Option<Vec<(&str, &str)>> = match &attr.value {
            Expr::Str(value, _) if root => value
                .split_whitespace()
                .map(|pair| pair.split_once('='))
                .collect(),
            _ => None,
        };
        let valid = pairs.is_some_and(|pairs| {
            pairs.iter().enumerate().all(|(i, (id, chord))| {
                IDS.contains(id)
                    && (*chord == "none" || menu_chord(chord).is_some_and(|c| !standard_chord(&c)))
                    && !pairs[..i].iter().any(|(earlier, _)| earlier == id)
            })
        });
        if !valid {
            return err("lower-menu-keys", format!(
                "`-exact-menu-keys` belongs to a root and takes a literal whitespace-separated list of id=chord, each id once, \
                 the chord `none` or one `aria-keyshortcuts` chord with Meta or Mod (`Meta+Shift+W`) that is not one of the host's or \
                 the system's own (⌘Q, ⌘W, ⌘H, ⌘M, ⌘-comma and the like); the ids: {}",
                IDS.join(", ")
            ), attr.span);
        }
    }
    Ok(())
}

/// A chord as the Mac host's menu holds it: its modifiers, in the order
/// Meta, Control, Alt, Shift, and its key, lowercased.
type MenuChord = (Vec<&'static str>, String);

/// One chord as `aria-keyshortcuts` spells it, with `Meta`, parsed as the
/// Mac host's shortcuts parse it (`ShortcutsMac.swift`, `Shortcut`): one
/// character, a named key or `F1` to `F35`, after any of `Meta`, `Control`,
/// `Alt` and `Shift`, which may repeat, as the host lets them.
fn menu_chord(chord: &str) -> Option<MenuChord> {
    let (held, key) = contract_analyze::split_chord(chord, "Meta").ok()?;
    const NAMED: &[&str] = &[
        "Enter",
        "Tab",
        "Escape",
        "Space",
        "Backspace",
        "Delete",
        "Insert",
        "ArrowUp",
        "ArrowDown",
        "ArrowLeft",
        "ArrowRight",
        "Home",
        "End",
        "PageUp",
        "PageDown",
        "Plus",
    ];
    let function = key
        .strip_prefix('F')
        .and_then(|n| n.parse::<u8>().ok())
        .is_some_and(|n| (1..=35).contains(&n) && key == format!("F{n}"));
    if !(key.chars().count() == 1 || NAMED.contains(&key) || function) {
        return None;
    }
    let mut modifiers = Vec::new();
    for name in ["Meta", "Control", "Alt", "Shift"] {
        if held.contains(&name) {
            modifiers.push(name);
        }
    }
    if !modifiers.contains(&"Meta") {
        return None;
    }
    let key = if key == "+" {
        "plus".to_owned()
    } else {
        key.to_lowercase()
    };
    Some((modifiers, key))
}

/// Whether `chord` is one the host's menu bar or macOS itself holds: the
/// app menu's, File's, Edit's (with Find and Spelling), View's, Go's,
/// Window's, Help's and Develop's (`DevMenuMac.swift`), AppKit's own Close
/// All and Minimize All, and the system's (app switching, Spotlight,
/// screenshots, Force Quit, Lock Screen, Log Out, the Dock, Emoji &
/// Symbols). A chord with Shift is also the one that types its shifted
/// character on a US layout, as AppKit matches a menu item by the typed
/// character: ⇧⌘; is ⌘:, and ⇧⌘= is ⌘+.
fn standard_chord(chord: &MenuChord) -> bool {
    const STANDARD: &[&str] = &[
        "Meta+q",
        "Meta+h",
        "Meta+Alt+h",
        "Meta+n",
        "Meta+o",
        "Meta+Shift+o",
        "Meta+w",
        "Meta+Alt+w",
        "Meta+m",
        "Meta+Alt+m",
        "Meta+,",
        "Meta+z",
        "Meta+Shift+z",
        "Meta+x",
        "Meta+c",
        "Meta+v",
        "Meta+Alt+Shift+v",
        "Meta+a",
        "Meta+f",
        "Meta+Alt+f",
        "Meta+g",
        "Meta+Shift+g",
        "Meta+e",
        "Meta+j",
        "Meta+:",
        "Meta+;",
        "Meta+0",
        "Meta+plus",
        "Meta+=",
        "Meta+-",
        "Meta+Control+s",
        "Meta+Control+f",
        "Meta+[",
        "Meta+?",
        "Meta+Shift+/",
        "Meta+r",
        "Meta+d",
        "Meta+Alt+t",
        "Meta+tab",
        "Meta+Shift+tab",
        "Meta+`",
        "Meta+space",
        "Meta+Alt+space",
        "Meta+Shift+3",
        "Meta+Shift+4",
        "Meta+Shift+5",
        "Meta+Alt+escape",
        "Meta+Control+q",
        "Meta+Control+space",
        "Meta+Shift+q",
        "Meta+Alt+Shift+q",
        "Meta+Shift+`",
        "Meta+Control+Shift+3",
        "Meta+Control+Shift+4",
        "Meta+Alt+d",
    ];
    const SHIFTED: &[(&str, &str)] = &[
        ("1", "!"),
        ("2", "@"),
        ("3", "#"),
        ("4", "$"),
        ("5", "%"),
        ("6", "^"),
        ("7", "&"),
        ("8", "*"),
        ("9", "("),
        ("0", ")"),
        ("-", "_"),
        ("=", "plus"),
        ("[", "{"),
        ("]", "}"),
        ("\\", "|"),
        (";", ":"),
        ("'", "\""),
        (",", "<"),
        (".", ">"),
        ("/", "?"),
        ("`", "~"),
    ];
    let (modifiers, key) = chord;
    let spelled = |modifiers: &[&str], key: &str| {
        STANDARD.contains(&format!("{}+{key}", modifiers.join("+")).as_str())
    };
    if spelled(modifiers, key) {
        return true;
    }
    let unshifted: Vec<&str> = modifiers
        .iter()
        .copied()
        .filter(|m| *m != "Shift")
        .collect();
    unshifted.len() < modifiers.len()
        && SHIFTED
            .iter()
            .any(|(base, shifted)| key == base && spelled(&unshifted, shifted))
}

/// HTML honours `popovertarget` and `commandfor` on a button only (HTML
/// §6.12, "the popover target attributes"; "the commandfor attribute"): on
/// any other node no host opens anything, so it is refused where it is
/// written.
pub(crate) fn check_invoker(tag: &str, attrs: &[Attr]) -> Result<(), LowerError> {
    if tag == "button" {
        return Ok(());
    }
    let Some(a) = attrs
        .iter()
        .find(|a| matches!(a.name.as_str(), "popovertarget" | "commandfor"))
    else {
        return Ok(());
    };
    err(
        "lower-invoker-tag",
        format!(
            "`{}` opens nothing on a `{tag}`: HTML honours it on a button only. Make the invoker a \
             `button` (`button appearance=\"none\"` keeps a composite's own look: its children \
             and layout, with the button's press, focus and role)",
            a.name
        ),
        a.span,
    )
}

/// HTML's `hr`, as the platform draws a separator (LLP 1115 §3; LLP
/// 1115.000 D10.3): one hairline, a single solid top edge one device pixel
/// thick (`-exact-hairline`) in the separator role (`-exact-separator`:
/// `separatorColor` on Apple), with no margin of its own, as `Divider()` and
/// a table's separator have none and the common resets zero an `hr`'s. In
/// place of the UA stylesheet's `margin: 0.5em auto` and its two-toned
/// `inset` 1px box, which the web's sheet resets (`host/web/index.html`);
/// its `overflow: hidden` stays. The edge is `currentcolor`, so an author's
/// `color`, `border-*` or `margin` still wins (LLP 1021 D1).
pub(crate) const HR: &[(StyleId, &str)] = &[
    (StyleId::BorderStyleTop, "solid"),
    (StyleId::BorderWidthTop, "-exact-hairline"),
    (StyleId::TextColor, "-exact-separator"),
    (StyleId::OverflowX, "hidden"),
    (StyleId::OverflowY, "hidden"),
];

/// A `dialog` whose role is `alertdialog` is presented as the platform's
/// confirmation, and its `closedby`, unless written, is what that
/// confirmation does (LLP 1115 D6; LLP 1115.000 D13.4), so every host and
/// the web's `dialog` behave alike. `alert` is whether its rows are an
/// alert's ([`Lowerer::check_menu_shapes`]). **An alert has no outside:**
/// `closerequest`, so Escape and Back cancel it and a tap outside does
/// nothing, as `UIAlertController(.alert)`, `NSAlert` and Material's dialog
/// do. Any other shape is the platform's chooser (an action sheet, a menu),
/// which a tap outside dismisses: `any`. The attributes with it added, or
/// `None` when nothing is implied.
pub(crate) fn implied_closedby(
    tag: &str,
    attrs: &[Attr],
    span: Span,
    alert: bool,
) -> Option<Vec<Attr>> {
    if tag != "dialog" || literal(attrs, "role") != Some("alertdialog") || has(attrs, "closedby") {
        return None;
    }
    let mut attrs = attrs.to_vec();
    attrs.push(Attr {
        name: "closedby".into(),
        value: Expr::Str(if alert { "closerequest" } else { "any" }.into(), span),
        span,
        written: crate::IMPLIED,
    });
    Some(attrs)
}

/// With `only` the command takes the button's place (LLP 1253.001 D1).
/// For a selection action, `display` then controls membership in the menu.
pub(crate) fn menu_only(
    lowerer: &Lowerer,
    tag: &str,
    attrs: &[Attr],
    span: Span,
    scope: &Scope,
) -> Result<Option<Vec<Attr>>, LowerError> {
    let host = lowerer.cx.shortcut_platform;
    let placement = literal(attrs, "-exact-menu").filter(|_| tag == "button");
    if placement == Some("shortcut only") {
        let fix = if !matches!(host, None | Some("ios")) {
            Some("requires iOS. Remove the placement and keep the visible button here.")
        } else if !has(attrs, "press")
            || !has(attrs, "aria-keyshortcuts")
            || literal(attrs, "aria-keyshortcuts").is_some_and(|keys| keys.trim().is_empty())
        {
            Some("needs press= and at least one chord in aria-keyshortcuts on the same button.")
        } else if ["command", "commandfor", "popovertarget", "toolbarPlacement"]
            .iter()
            .any(|name| has(attrs, name))
        {
            Some("takes a press action alone. Put command, commandfor, popovertarget or toolbarPlacement on a separate button.")
        } else if has(attrs, "display") {
            Some("has no box. Remove display and use disabled to suspend the shortcut.")
        } else {
            None
        };
        if let Some(fix) = fix {
            return err(
                "lower-menu-placement",
                format!(r#"`-exact-menu="shortcut only"` {fix}"#),
                span,
            );
        }
    }
    let Some(placement) = placement.filter(|placement| {
        matches!(*placement, "selection only" | "shortcut only")
            || host == Some("macos") && contract_syntax::menu_words(placement).1.contains(&"only")
    }) else {
        return Ok(None);
    };
    let mut attrs = attrs.to_vec();
    let shown = attrs.iter().rev().find(|a| a.name == "display").cloned();
    if let Some(display) = shown.filter(|_| placement == "selection only") {
        let ty = scope.probe(&display.value, &lowerer.types.shapes);
        let ty = ty.unwrap_or(Ty::Unknown);
        lowerer.check_style(&display, &[StyleId::Display], &ty, &[], scope)?;
        let word = |word: &str| Box::new(Expr::Str(word.into(), display.span));
        let value = match &display.value {
            Expr::Str(value, _) if value != "none" => {
                return err(
                    "lower-menu-placement",
                    "a button with `-exact-menu=\"selection only\"` has no box, so this `display` has no effect. Remove it. To leave the action out of the menu at times, write a condition, as in `display=(ready ? \"flex\" : \"none\")`",
                    display.span,
                );
            }
            Expr::Str(..) => *word("selection"),
            shown => Expr::choice(
                Expr::Binary(
                    BinOp::Eq,
                    Box::new(shown.clone()),
                    word("none"),
                    display.span,
                ),
                word("selection"),
                word("selection only"),
                display.span,
            ),
        };
        attrs.retain(|a| a.name != "-exact-menu");
        attrs.push(Attr {
            name: "-exact-menu".into(),
            value,
            span: display.span,
            written: crate::IMPLIED,
        });
    }
    // The other hosts draw a button of the menu bar, so its styles can say how.
    attrs.retain(|a| a.name != "display");
    attrs.push(Attr {
        name: "display".into(),
        value: Expr::Str("none".into(), span),
        span,
        written: crate::IMPLIED,
    });
    Ok(Some(attrs))
}

/// The most of `rows` that can show at once: rows on different arms of one
/// `if` or `match` never show together, so a choice counts its fullest
/// arm. `depth` is how far along each row's path of arms this looks.
fn most(rows: &[&Row], depth: usize) -> usize {
    let mut here = 0;
    let mut choices: std::collections::BTreeMap<
        usize,
        std::collections::BTreeMap<usize, Vec<&Row>>,
    > = Default::default();
    for row in rows {
        match row.arms.get(depth) {
            None => here += 1,
            Some(&(choice, arm)) => choices
                .entry(choice)
                .or_default()
                .entry(arm)
                .or_default()
                .push(row),
        }
    }
    let fullest = |arms: &std::collections::BTreeMap<usize, Vec<&Row>>| {
        arms.values().map(|rows| most(rows, depth + 1)).max()
    };
    here + choices.values().filter_map(fullest).sum::<usize>()
}

/// Whether a confirmation's rows, as written, are an alert's: the shape
/// rule every host presents by (`exact_kernel_style::confirmation::is_alert`),
/// read off the source. It counts the most rows that can show at once: a
/// text on any arm is its text, and a button under `for` can be any
/// number of buttons, so it is a chooser's. Where an `if` leaves a state
/// that is not an alert's, the host that meets it presents what it finds.
fn alert_shaped(rows: &[Row]) -> bool {
    let of = |keep: &dyn Fn(&Row) -> bool| rows.iter().filter(|r| keep(r)).collect::<Vec<_>>();
    // A prompt field or a labelled checkbox can supply the question.
    let texts = of(&|r| r.tag == "text" || text_field(r) || r.checkbox());
    let actions = of(&|r| r.tag == "button" && !r.cancel());
    let cancels = of(&|r| r.tag == "button" && r.cancel());
    !actions.iter().chain(&cancels).any(|r| r.repeats)
        && exact_kernel_style::confirmation::is_alert(
            texts.len(),
            most(&actions, 0),
            most(&cancels, 0),
        )
}

/// HTML's one-line text fields, what a prompt asks with
/// (`UIAlertController.addTextField`, `NSAlert.accessoryView`): an `input`
/// whose `type` edits a line of text. A `type` known only at run time is
/// the host's to read.
fn text_field(row: &Row) -> bool {
    const TYPES: &[&str] = &[
        "text", "password", "email", "url", "search", "tel", "number",
    ];
    row.tag == "input" && literal(&row.attrs, "type").is_none_or(|t| TYPES.contains(&t))
}

pub(super) fn editor_placement(attr: &Attr) -> Result<bool, LowerError> {
    let placement = match attr.name.as_str() {
        "toolbarPlacement" => "keyboard",
        "command" => "capture-text-from-camera",
        _ => return Ok(false),
    };
    if let Expr::Str(value, _) = &attr.value {
        return Ok(value == placement);
    }
    // Other commands, including dynamic dialog commands, keep their own host checks.
    let mut choices = Vec::new();
    crate::values::string_leaves(&attr.value, &mut choices);
    if !choices.iter().any(|(value, _)| *value == placement) {
        return Ok(false);
    }
    err(
        "lower-menu-placement",
        r#"Write `toolbarPlacement="keyboard"` and `command="capture-text-from-camera"` as literals so the compiler can pair each button with its editor."#,
        attr.span,
    )
}

pub(super) fn scan_text(attrs: &[Attr]) -> bool {
    literal(attrs, "command") == Some("capture-text-from-camera")
}

pub(super) fn literal<'a>(attrs: &'a [Attr], name: &str) -> Option<&'a str> {
    match &attrs.iter().rev().find(|a| a.name == name)?.value {
        Expr::Str(v, _) => Some(v),
        _ => None,
    }
}

/// A system header button (LLP 1172.023.000 R10) or an alert's Cancel (LLP 1115 D6).
pub(crate) const BUTTON_ROLE: &str = "-exact-button-role";

/// A click sends only `press` before `close`. Escape and Back send `cancel`
/// instead. Give the two paths the same action without observing every close.
pub(crate) fn alert_cancel(
    tag: &str,
    attrs: &[Attr],
    children: &[Node],
) -> Result<Option<(Vec<Attr>, Vec<Node>)>, LowerError> {
    if tag != "dialog" || literal(attrs, "role") != Some("alertdialog") {
        return Ok(None);
    }
    let mut buttons = children.iter().enumerate().filter_map(|(i, node)| {
        let Node::Element {
            tag, attrs, span, ..
        } = node
        else {
            return None;
        };
        (tag == "button" && literal(attrs, BUTTON_ROLE) == Some("cancel"))
            .then_some((i, attrs, *span))
    });
    let Some((index, button, span)) = buttons.next() else {
        return Ok(None);
    };
    let refuse = |why| err("lower-alertdialog", why, span);
    if buttons.next().is_some() {
        return refuse("An alert has only one Cancel button. Remove the second cancel role.");
    }
    if has(attrs, "cancel") {
        return refuse("The Cancel button supplies the alert's `cancel=` action. Remove `cancel=` from the dialog or leave the button without a role and `press`.");
    }
    if has(button, "disabled") || has(button, "inert") || has(button, "destructive") {
        return refuse("An alert's Cancel must always be available. Remove `disabled`, `inert` and `destructive` from this button.");
    }
    let Some(press) = button.iter().rev().find(|a| a.name == "press") else {
        return refuse("A closing button without `press` is already Cancel. Leave off `-exact-button-role` or add a `press` action.");
    };
    if literal(attrs, "id").is_none()
        || literal(button, "commandfor") != literal(attrs, "id")
        || literal(button, "command") != Some("close")
    {
        return refuse("Give the alert a literal `id` and its Cancel button the same `commandfor` and `command=\"close\"`.");
    }
    let mut dialog = attrs.to_vec();
    dialog.push(Attr {
        name: "cancel".into(),
        written: crate::IMPLIED,
        ..press.clone()
    });
    let mut rows = children.to_vec();
    if let Node::Element { attrs, .. } = &mut rows[index] {
        for role in attrs.iter_mut().filter(|a| a.name == BUTTON_ROLE) {
            role.name = "alertPart".into();
            role.written = crate::IMPLIED;
        }
    }
    Ok(Some((dialog, rows)))
}

/// How serious a native alert is (LLP 1258.001).
const SEVERITY: &str = "-exact-severity";

fn has(attrs: &[Attr], name: &str) -> bool {
    attrs.iter().any(|a| a.name == name)
}

/// A confirmation's direct rows, as its host reads them: `for`, `if`
/// and `match` are not elements, so the rows they produce are its rows.
/// `repeats` is whether a row is inside a `for`; `arms` is the `if` and
/// `match` arms it is on, outermost first, each as the choice node's address
/// and the arm's index. Addresses, not spans: a component used on two arms
/// is inlined as two nodes with one span.
struct Row<'a> {
    tag: &'a str,
    positional: &'a [Expr],
    attrs: Vec<Attr>,
    span: Span,
    repeats: bool,
    arms: Vec<(usize, usize)>,
}

impl Row<'_> {
    fn cancel(&self) -> bool {
        !has(&self.attrs, "press") || literal(&self.attrs, "alertPart") == Some("cancel")
    }

    fn checkbox(&self) -> bool {
        self.tag == "input" && literal(&self.attrs, "type") == Some("checkbox")
    }

    /// Whether `self` and `other` are on different arms of one `if` or
    /// `match`, so never both present.
    fn exclusive(&self, other: &Row) -> bool {
        for (a, b) in self.arms.iter().zip(&other.arms) {
            if a.0 != b.0 {
                return false;
            }
            if a.1 != b.1 {
                return true;
            }
        }
        false
    }
}

/// Where a button says which system button it stands for, if it says so in the right place.
pub(crate) fn check_button_role(
    tag: &str,
    parent: Option<&str>,
    attrs: &[Attr],
) -> Result<Option<Span>, LowerError> {
    let Some(a) = attrs.iter().rev().find(|a| a.name == BUTTON_ROLE) else {
        return Ok(None);
    };
    if tag != "button"
        || parent != Some("header")
        || !(has(attrs, "press") || has(attrs, "commandfor"))
    {
        return err(
            "lower-attr-tag",
            "`-exact-button-role` needs a button with `press` or `commandfor` directly in a route’s `header`. A closing button with `press` directly in a `dialog role=\"alertdialog\"` also takes `-exact-button-role=\"cancel\"`. Move the button or remove the attribute",
            a.span,
        );
    }
    if literal(attrs, BUTTON_ROLE).is_none() {
        return err(
            "lower-attr-value",
            r#"Write `-exact-button-role` as "close", "cancel" or "confirm". For a role that changes, put one button in each arm of an `if`"#,
            a.span,
        );
    }
    Ok(Some(a.span))
}

impl Lowerer<'_> {
    /// `hr` is void; a popover or `dialog` whose role is `alertdialog` is a
    /// confirmation, which an Apple host presents as the platform's sheet.
    /// Its rows are text, an optional picture, prompt field and suppression checkbox,
    /// actions (a `button` with `press` that hides it) and at most one
    /// cancel (a closing button without `press` or with the cancel role), with at least one
    /// action unless it is an alert with no field: text and its one
    /// button, the platform's one-button alert ("Couldn't save." and OK). What a
    /// literal shows breaks that is refused;
    /// a value known only at run time is left to the host. Returns whether
    /// it is a confirmation whose rows are an alert's ([`alert_shaped`]),
    /// which decides the `closedby` a `dialog` implies and may take.
    pub(crate) fn check_menu_shapes(
        &mut self,
        tag: &str,
        parent: Option<&str>,
        attrs: &[Attr],
        children: &[Node],
        span: Span,
    ) -> Result<bool, LowerError> {
        if tag == "hr" {
            if let Some(child) = children.first() {
                return err(
                    "lower-void",
                    "`hr` is a void element, HTML's separator: it takes no children",
                    child.span(),
                );
            }
        }
        const RETURN: &str = "-exact-return-presses";
        if let Some(a) = attrs.iter().rev().find(|a| a.name == RETURN) {
            if literal(attrs, RETURN) == Some("default") {
                let header = parent == Some("header")
                    && has(attrs, "press")
                    && !has(attrs, "popovertarget")
                    && !has(attrs, "commandfor");
                if tag != "button"
                    || (!header && self.menu_parent != Some(crate::menu_rows::Parent::Alert))
                {
                    return err(
                        "lower-attr-tag",
                        r#"`-exact-return-presses="default"` needs an alert button or a button with a `press` handler directly in a route’s `header`. Move the action there or remove the attribute"#,
                        a.span,
                    );
                }
                if let Some(sites) = &mut self.sites {
                    sites.return_default.get_or_insert(a.span);
                }
            } else if tag == "button" {
                return err(
                    "lower-attr-value",
                    r#"On a button, write `-exact-return-presses="default"` literally. Put "descendants" or "none" on its container"#,
                    a.span,
                );
            }
        }
        if let Some(at) = check_button_role(tag, parent, attrs)? {
            if let Some(sites) = &mut self.sites {
                sites.button_role.get_or_insert(at);
            }
        }
        if tag == "header" {
            let mut rows = Vec::new();
            self.rows(children, false, &mut Vec::new(), &mut rows);
            let defaults: Vec<_> = rows
                .iter()
                .filter(|r| literal(&r.attrs, RETURN) == Some("default"))
                .collect();
            if let Some(first) = defaults.first() {
                if !matches!(
                    self.nav_place,
                    crate::routes::NavPlace::InRoute {
                        bar_child: true,
                        ..
                    }
                ) || literal(attrs, "appearance") == Some("none")
                {
                    return err(
                        "lower-attr-tag",
                        r#"`-exact-return-presses="default"` needs a native navigation bar. Put the header first in a keyed route with `navigationBar="auto"` and remove `appearance="none"`"#,
                        first.span,
                    );
                }
                if defaults.iter().any(|r| r.repeats) || most(&defaults, 0) > 1 {
                    return err(
                        "lower-attr-value",
                        r#"Only one visible header button can take `-exact-return-presses="default"`. Remove it from the other buttons and keep it outside repeated rows"#,
                        first.span,
                    );
                }
            }
        }
        let dialog = tag == "dialog";
        let confirmation =
            literal(attrs, "role") == Some("alertdialog") && (dialog || has(attrs, "popover"));
        if let Some(a) = attrs
            .iter()
            .find(|a| a.name == "-exact-prevents-app-termination")
        {
            if !confirmation {
                return err(
                    "lower-attr-tag",
                    r#"`-exact-prevents-app-termination` needs a `dialog` with `role="alertdialog"`. Move it there or remove it"#,
                    a.span,
                );
            }
            if !matches!(a.value, Expr::Bool(..)) {
                return err(
                    "lower-attr-value",
                    "Write `-exact-prevents-app-termination=true` or `false`, or omit it for the macOS default",
                    a.span,
                );
            }
            if let Some(sites) = &mut self.sites {
                sites.alert_quit.get_or_insert(a.span);
            }
        }
        if let Some(a) = attrs.iter().rev().find(|a| a.name == SEVERITY) {
            if !confirmation {
                return err(
                    "lower-attr-tag",
                    r#"`-exact-severity` needs a `dialog` with `role="alertdialog"`. Write it there or remove it"#,
                    a.span,
                );
            }
            if literal(attrs, SEVERITY) != Some("critical") {
                return err(
                    "lower-attr-value",
                    r#"Write `-exact-severity="critical"`, or leave it out for an ordinary alert. For a severity that changes, use two dialogs"#,
                    a.span,
                );
            }
            if let Some(sites) = &mut self.sites {
                sites.severity.get_or_insert(a.span);
            }
        }
        if !confirmation {
            return Ok(false);
        }
        let mut rows = Vec::new();
        self.rows(children, false, &mut Vec::new(), &mut rows);
        let alert = alert_shaped(&rows);
        for (index, row) in rows.iter().enumerate().filter(|(_, r)| r.checkbox()) {
            if row.repeats
                || !row.arms.is_empty()
                || rows[..index]
                    .iter()
                    .any(|r| r.checkbox() || r.tag == "button")
                || !alert
                || !dialog
                || has(attrs, "popover")
                || has(attrs, "closedby") && literal(attrs, "closedby") != Some("closerequest")
            {
                return err(
                    "lower-alertdialog",
                    "An alert takes one direct checkbox before its buttons, outside `if`, `match` and `for`. Include a Cancel button and at most two actions. For other layouts use a plain `dialog`.",
                    row.span,
                );
            }
            if !has(&row.attrs, "aria-label")
                || literal(&row.attrs, "aria-label").is_some_and(|s| s.trim().is_empty())
                || !has(&row.attrs, "checked")
                || !has(&row.attrs, "change")
                || row
                    .positional
                    .iter()
                    .any(|word| contract_syntax::is_input_switch(row.tag, word))
                || literal(&row.attrs, "role") == Some("switch")
            {
                return err(
                    "lower-alertdialog",
                    "Use a labelled, bound checkbox without `switch`, as in `input type=\"checkbox\" bind=suppress aria-label=\"Do not ask again\"`.",
                    row.span,
                );
            }
            if let Some(sites) = &mut self.sites {
                sites.alert_checkboxes.insert(row.span);
            }
        }
        let mut icons: Vec<&Row> = Vec::new();
        let pictures = rows.iter().filter(|r| r.tag == "image");
        for row in pictures.filter(|_| alert && dialog) {
            if row.repeats || icons.iter().any(|earlier| !earlier.exclusive(row)) {
                return err(
                    "lower-alertdialog",
                    "An alert has room for one `image`, outside `for`. Remove this one, or use a plain `dialog`.",
                    row.span,
                );
            }
            icons.push(row);
            if let Some(sites) = &mut self.sites {
                sites.alert_icon.get_or_insert(row.span);
            }
        }
        let mut defaults: Vec<&Row> = Vec::new();
        for row in rows
            .iter()
            .filter(|r| literal(&r.attrs, RETURN) == Some("default"))
        {
            if !alert
                || (has(attrs, "closedby") && literal(attrs, "closedby") != Some("closerequest"))
            {
                return err(
                    "lower-alertdialog",
                    r#"An action sheet cannot take `-exact-return-presses="default"`. Remove it or use an alert with text, one cancel and at most three buttons"#,
                    row.span,
                );
            }
            if defaults.iter().any(|earlier| !earlier.exclusive(row)) {
                return err(
                    "lower-alertdialog",
                    r#"Only one visible alert button can take `-exact-return-presses="default"`. Remove it from the other button"#,
                    row.span,
                );
            }
            defaults.push(row);
        }
        // A prompt asks one thing, whatever its `id`:
        // fields on arms of one `if` or `match` never show together.
        let fields: Vec<&Row> = rows.iter().filter(|r| text_field(r)).collect();
        if let Some(field) = fields.iter().find(|f| f.repeats) {
            return err(
                "lower-alertdialog",
                "alertdialog has a text field inside `for`, which can repeat, and a prompt has one",
                field.span,
            );
        }
        if most(&fields, 0) > 1 {
            let second = fields
                .iter()
                .enumerate()
                .find(|(i, f)| fields[..*i].iter().any(|e| !e.exclusive(f)))
                .map_or(fields[1], |(_, f)| *f);
            return err(
                "lower-alertdialog",
                "alertdialog has a second text field; a prompt asks one thing (one `input`, or one on each arm of an `if` or `match`)",
                second.span,
            );
        }
        let Some(id) = literal(attrs, "id") else {
            return Ok(alert);
        };
        // An unwritten `closedby` is implied (`implied_closedby`); one written
        // otherwise asks for what the native confirmation of this shape
        // cannot do (LLP 1115.000 D13.4). An alert has no outside and always
        // has its cancel: `closerequest`, or `any` for the platform's
        // dismissible form. A chooser is dismissed by a tap outside: `any`.
        let closedby = attrs.iter().rev().find(|a| a.name == "closedby");
        if let Some(Expr::Str(value, _)) = closedby.filter(|_| dialog).map(|c| &c.value) {
            let refused = match (alert, value.as_str()) {
                (_, "any") | (true, "closerequest") => None,
                (true, "none") => Some("an alert always has its cancel, which Escape and Back press, so it is `closedby=\"closerequest\"` (leave it unwritten: a tap outside does nothing), or `closedby=\"any\"` for the platform's dismissible form, an action sheet or a light-dismiss dialog"),
                (true, _) => Some("an alert's is `closerequest` (leave it unwritten: Escape and Back cancel it, a tap outside does nothing) or `any`, the platform's dismissible form"),
                (false, _) => Some("with no explanatory text, no cancel, more than three buttons or a button under `for` it is the platform's chooser (an action sheet, a menu), which a tap outside dismisses, so it is `closedby=\"any\"` (leave it unwritten)"),
            };
            if let Some(why) = refused {
                return err(
                    "lower-alertdialog",
                    format!(
                        "alertdialog `dialog` `{id}` cannot take `closedby=\"{value}\"`: {why}"
                    ),
                    span,
                );
            }
        }
        // How it hides this one: the popover's `popovertarget` with
        // `popovertargetaction="hide"` in any case of letters, the dialog's
        // `commandfor` with `command="close"`. `None` without a literal.
        let (target, action, hide) = if dialog {
            ("commandfor", "command", "close")
        } else {
            ("popovertarget", "popovertargetaction", "hide")
        };
        let hides = |attrs: &[Attr]| -> Option<bool> {
            let names = |name| attrs.iter().any(|a| a.name == name);
            if !names(target) {
                return Some(false);
            }
            let to = literal(attrs, target)?;
            let how = if names(action) {
                literal(attrs, action)?
            } else {
                "toggle"
            };
            Some(to == id && (how == hide || !dialog && how.eq_ignore_ascii_case(hide)))
        };
        let how = format!("`{target}=\"{id}\" {action}=\"{hide}\"`");
        let refuse = |row: &Row, why: String| {
            err(
                "lower-alertdialog",
                format!("alertdialog `{id}` cannot be presented as a native confirmation: {why}. Its rows are text, one `image` (in a `dialog`), text fields (`input`), actions (a `button` with `press` and {how}) and at most one cancel (a `button` with {how} and no `press`, or a dialog button with `press` and `-exact-button-role=\"cancel\"`)"),
                row.span,
            )
        };
        let mut actions = 0;
        let mut cancels: Vec<&Row> = Vec::new();
        for row in &rows {
            match row.tag {
                "text" => {}
                "image" if alert && dialog => {}
                // A prompt (a rename's): the alert with a text field, whose
                // edits are the field's `input` as typing in place is.
                "input" if text_field(row) || row.checkbox() => {}
                // The hosts present buttons only; a `link` is refused as
                // any other element row is.
                "button" if !row.cancel() => {
                    if hides(&row.attrs) == Some(false) {
                        return refuse(row, format!("this action's `press` does not also hide it ({how})"));
                    }
                    actions += 1;
                }
                "button" => match hides(&row.attrs) {
                    Some(false) => {
                        return refuse(row, "this `button` has no `press` and does not hide it, so it is neither an action nor the cancel".into())
                    }
                    _ if row.repeats => {
                        return refuse(row, "a cancel inside `for` can repeat, and there is at most one".into())
                    }
                    _ => cancels.push(row),
                },
                // A modal laid out as a column of rows is a sheet.
                other => return refuse(row, format!("a `{other}` row is not text, an action or the cancel; a modal you lay out yourself is a sheet, a route with `navigationPresentation=\"modal\"` (`contract vocab navigation-stack`)")),
            }
        }
        for (i, later) in cancels.iter().enumerate() {
            if cancels[..i].iter().any(|earlier| !earlier.exclusive(later)) {
                return refuse(later, "a second cancel; there is at most one".into());
            }
        }
        if let Some(field) = fields.first().filter(|_| !alert) {
            return refuse(field, "a text field belongs to the alert's shape, a prompt: with it one cancel and at most three buttons in all, none under `for`".into());
        }
        // A chooser with nothing to choose is no presentation, and a
        // prompt's answer goes to an action; an alert's one button (text
        // and its cancel) is the platform's own.
        if actions == 0 && (!alert || !fields.is_empty()) {
            return err(
                "lower-alertdialog",
                format!(
                    "alertdialog `{id}` has no action: give it a `button` with `press` and {how}, or make it an alert that tells, with explanatory `text` and its one closing `button`"
                ),
                span,
            );
        }
        Ok(alert)
    }

    /// The element rows `nodes` produce, through `for`, `if` and `match`;
    /// `arms` is the path of arms `nodes` are on.
    fn rows<'n>(
        &self,
        nodes: &'n [Node],
        repeats: bool,
        arms: &mut Vec<(usize, usize)>,
        out: &mut Vec<Row<'n>>,
    ) {
        for node in nodes {
            let choice = std::ptr::from_ref(node) as usize;
            let branches: Vec<&'n [Node]> = match node {
                Node::Element {
                    tag,
                    positional,
                    attrs,
                    span,
                    ..
                } => {
                    let mut all = self
                        .class_rows(attrs)
                        .ok()
                        .flatten()
                        .map_or_else(Vec::new, |(_, rows)| rows);
                    all.extend(attrs.iter().cloned());
                    out.push(Row {
                        tag,
                        positional,
                        attrs: all,
                        span: *span,
                        repeats,
                        arms: arms.clone(),
                    });
                    continue;
                }
                Node::When {
                    then, otherwise, ..
                } => vec![then, otherwise],
                Node::Match { some, none, .. } => vec![&some.1, none],
                Node::MatchArms { arms, .. } => arms.iter().map(|a| a.body.as_slice()).collect(),
                Node::Let { body, .. }
                | Node::WithStyle { body, .. }
                | Node::Section { body, .. } => {
                    self.rows(body, repeats, arms, out);
                    continue;
                }
                Node::Each { body, .. } => {
                    self.rows(body, true, arms, out);
                    continue;
                }
                // A component's use is inlined before lowering; a slot's
                // fill is its caller's to check.
                Node::Use { .. }
                | Node::Children { .. }
                | Node::Empty(_)
                | Node::Hole(_)
                | Node::Slot { .. } => continue,
            };
            for (arm, branch) in branches.into_iter().enumerate() {
                arms.push((choice, arm));
                self.rows(branch, repeats, arms, out);
                arms.pop();
            }
        }
    }
}

/// The other key in a directional pair, unless the chord is physical.
pub fn opposite(chord: &str) -> Option<String> {
    if chord.starts_with("Physical+") {
        return None;
    }
    let key = chord.rsplit('+').next()?;
    let other = match key {
        "[" => "]",
        "]" => "[",
        "{" => "}",
        "}" => "{",
        "(" => ")",
        ")" => "(",
        "<" => ">",
        ">" => "<",
        "ArrowLeft" => "ArrowRight",
        "ArrowRight" => "ArrowLeft",
        _ => return None,
    };
    Some(format!("{}{other}", &chord[..chord.len() - key.len()]))
}

impl Lowerer<'_> {
    // Keep the names visible at the declaration, counting intervening
    // regions so item and match reads still address the outer frame.
    pub(super) fn direction_scope(declared: &Scope, here: &Scope) -> Scope {
        let mut scope = declared.clone();
        for _ in declared.region_depth()..here.region_depth() {
            scope.push_region(None);
        }
        scope
    }

    /// Emit a binding or its label from the same pair of effective chords.
    pub(super) fn directional_shortcut(
        &mut self,
        asm: &mut exact_plan::asm::Asm,
        text: &str,
        label: Option<&str>,
        scope: &Scope,
        locals: &mut u16,
    ) -> Result<bool, LowerError> {
        use exact_plan::Opcode;
        if !text.split_whitespace().any(|c| opposite(c).is_some()) {
            return Ok(false);
        }
        let render = |rtl: bool| {
            if let Some(host) = label {
                let flipped = rtl.then(|| opposite(text)).flatten();
                return exact_stdlib::shortcut::label(flipped.as_deref().unwrap_or(text), host);
            }
            text.split_whitespace()
                .map(|c| match opposite(c) {
                    Some(other) => format!("Physical+{}", if rtl { &other } else { c }),
                    None => c.to_owned(),
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        let end = asm.label();
        if let Some(direction) = self.shortcut_direction.take() {
            if let Expr::Str(word, _) = &direction.0 {
                asm.str(self.b.str(&render(word == "rtl")));
                self.shortcut_direction = Some(direction);
                return Ok(true);
            }
            // The direction expression may itself call formatShortcut.
            let outer = Self::direction_scope(&direction.1, scope);
            // A shared component called outside a directed subtree passes
            // the empty string. Keep the locale or system default there.
            if matches!(&direction.0, Expr::Ident(name, _) if name == crate::components::DIRECTION)
            {
                let explicit = asm.label();
                crate::expr::compile(self, asm, &direction.0, &outer, locals)?;
                asm.str(self.b.str(""))
                    .simple(Opcode::Eq)
                    .jump_if_false(explicit);
                if !self.directional_shortcut(asm, text, label, scope, locals)? {
                    let fallback = label.map(|_| render(false));
                    asm.str(self.b.str(fallback.as_deref().unwrap_or(text)));
                }
                asm.jump(end).place(explicit);
            }
            crate::expr::compile(self, asm, &direction.0, &outer, locals)?;
            self.shortcut_direction = Some(direction);
            asm.str(self.b.str("rtl")).simple(Opcode::Eq);
        } else if let Some(strings) = &self.types.shapes.strings {
            let direction = icu_locale::LocaleDirectionality::new_extended();
            let rtl: Vec<_> = strings
                .tables
                .keys()
                .filter(|name| {
                    name.parse::<icu_locale::Locale>()
                        .ok()
                        .is_some_and(|locale| direction.is_right_to_left(&locale.id))
                })
                .cloned()
                .collect();
            if rtl.is_empty() {
                return Ok(false);
            }
            let slot = self.locale_slot()?;
            for name in &rtl {
                asm.str(self.b.str(name));
            }
            asm.list(crate::expr::members(rtl.len(), self.root.span)?)
                .load_slot(slot)
                .call(exact_plan::Stdlib::Includes);
        } else {
            return Ok(false);
        }
        let ltr = asm.label();
        asm.jump_if_false(ltr)
            .str(self.b.str(&render(true)))
            .jump(end);
        asm.place(ltr).str(self.b.str(&render(false))).place(end);
        Ok(true)
    }
}
