//! Every kind of member times every way to use it: a store and the same members written by hand
//! make the same plan, or the same diagnostic at the matching line (LLP 1035.005.004 D2).

use crate::folder::Folder;
use crate::stores_within::assert_store_line;
use std::path::Path;

/// A kind of member. In each text `§draft` is `desk.draft` with a store and `draft` by hand, and
/// `{a|b}` is `a` with a store and `b` by hand. `~focus` is `focus` in a store and `heldfocus` by
/// hand: the plan keeps one copy of a text, which `focus` by hand would share with the command.
#[derive(Clone, Copy)]
struct Kind {
    name: &'static str,
    members: &'static str,
    /// Another store, which `members` names.
    below: &'static str,
    /// What the owner shows.
    owner: &'static str,
    /// What a component below it shows.
    reader: &'static str,
    /// What that component injects by hand: name, type and provided value.
    injects: &'static [(&'static str, &'static str, &'static str)],
    /// A condition that reads the member.
    when: &'static str,
    /// A statement of the owner that calls an action.
    call: &'static str,
    /// The reader takes what its test needs of the request, where by hand it takes the answer.
    /// Its plans cannot be equal, so only what is refused is compared, except in the owner.
    alike: bool,
    /// The call breaks the `where` of a parameter. An inject by hand has no `where`, so there only
    /// the owner refuses the call. A reader of a store refuses it too.
    bounded: bool,
    /// Only the root can have the member, and by hand a component that nobody shows is refused.
    kept: bool,
    /// The members without a `where`. Nobody can provide an action by hand whose parameter has
    /// one, so there the store makes the plan that these members make by hand.
    unbounded: Option<&'static str>,
}

const NOTHING: Kind = Kind {
    name: "",
    members: "",
    below: "",
    owner: "      text \"x\"\n",
    reader: "      text \"x\"\n",
    injects: &[],
    when: "true",
    call: "ran = true",
    alike: false,
    bounded: false,
    kept: false,
    unbounded: None,
};

const KINDS: &[Kind] = &[
    Kind {
        name: "state",
        members: "  state draft = \"\"\n  action edit(value: string):\n    draft = value\n",
        owner: "      text §draft\n      button \"Owner\" press=§edit(\"a\")\n",
        reader: "      input value=§draft input=§edit aria-label=\"Draft\"\n",
        injects: &[
            ("draft", "string", "draft"),
            ("edit", "action(string)", "edit"),
        ],
        when: "§draft != \"\"",
        call: "§edit(\"b\")",
        ..NOTHING
    },
    Kind {
        name: "state with where",
        members: "  state count: number where 0..10 = 0\n  action put(to: number where 0..10):\n    count = to\n",
        owner: "      text `${§count}`\n      button \"Reset\" press=§put(1)\n",
        reader: "      text `${§count}`\n",
        injects: &[("count", "number", "count")],
        when: "§count > 0",
        call: "§put(2)",
        unbounded: Some("  state count: number = 0\n  action put(to: number):\n    count = to\n"),
        ..NOTHING
    },
    Kind {
        name: "state outside its where",
        members: "  state count: number where 0..10 = 0\n  action put:\n    count = 11\n",
        owner: "      text `${§count}`\n      button \"Reset\" press=§put\n",
        reader: "      text `${§count}`\n",
        injects: &[("count", "number", "count")],
        when: "§count > 0",
        call: "§put()",
        ..NOTHING
    },
    Kind {
        name: "argument outside its where",
        members: "  state count: number = 0\n  action put(to: number where 0..10):\n    count = to\n",
        owner: "      text `${§count}`\n",
        reader: "      text `${§count}`\n",
        injects: &[("count", "number", "count")],
        when: "§count > 0",
        call: "§put(11)",
        bounded: true,
        ..NOTHING
    },
    Kind {
        name: "state that starts outside its where",
        members: "  state count: number where 0..10 = 11\n",
        owner: "      text `${§count}`\n",
        reader: "      text `${§count}`\n",
        injects: &[("count", "number", "count")],
        when: "§count > 0",
        ..NOTHING
    },
    Kind {
        name: "where that its type does not admit",
        members: "  state title: string where 0..10 = \"a\"\n  action put(to: string where 0..10):\n    title = to\n",
        owner: "      text §title\n",
        reader: "      text §title\n",
        injects: &[("title", "string", "title")],
        when: "§title != \"\"",
        call: "§put(\"b\")",
        ..NOTHING
    },
    Kind {
        name: "derive",
        members: "  state draft = \"a\"\n  derive long = draft.length > 3\n  derive twice = long ? draft : `${draft}${draft}`\n",
        owner: "      if §long:\n        text §twice\n",
        reader: "      text (§long ? \"Wide\" : \"Narrow\")\n",
        injects: &[("long", "bool", "long")],
        when: "§long",
        ..NOTHING
    },
    Kind {
        name: "resource with a gate",
        members: "  state open = false\n  resource order = getOrder(\"7\") when open as shape Order else empty()\n  action show:\n    open = true\n    refresh order\n",
        owner: "      match §order:\n        case Ok(o):\n          text o.title\n        case Idle:\n          text \"Closed\"\n        case _:\n          text \"Wait\"\n",
        reader: "      text §order.title\n      button \"Show\" press=§show\n",
        injects: &[("order", "Order", "order"), ("show", "action()", "show")],
        when: "§order.title != \"\"",
        call: "§show()",
        ..NOTHING
    },
    Kind {
        name: "resource with a gate, read as idle",
        members: "  state open = false\n  resource order = getOrder(\"7\") when open as shape Order else empty()\n",
        owner: "      text §order.title\n",
        reader: "      if {desk.order is Idle|idle}:\n        text \"Closed\"\n",
        injects: &[("idle", "bool", "order is Idle")],
        when: "§open",
        alike: true,
        ..NOTHING
    },
    Kind {
        name: "resource of a page on screen",
        members: "  resource order = getOrder(\"7\") when visitVisible() as shape Order else empty()\n",
        owner: "      text §order.title\n",
        reader: "      text §order.title\n      if {pending(desk.order)|waits}:\n        text \"Wait\"\n",
        injects: &[
            ("order", "Order", "order"),
            ("waits", "bool", "pending(order)"),
        ],
        when: "§order.title != \"\"",
        ..NOTHING
    },
    Kind {
        name: "resource of a page on screen, read as idle",
        members: "  resource order = getOrder(\"7\") when visitVisible() as shape Order else empty()\n",
        owner: "      if §order is Idle:\n        text \"Hidden\"\n",
        reader: "      if {desk.order is Idle|idle}:\n        text \"Hidden\"\n",
        injects: &[("idle", "bool", "order is Idle")],
        alike: true,
        ..NOTHING
    },
    Kind {
        name: "resource passed on, whose status is read there",
        members: "  resource order = getOrder(\"7\") as shape Order else empty()\n",
        owner: "      Show(order=§order)\n",
        reader: "      Show(order=§order)\n",
        injects: &[("order", "Order", "order")],
        when: "§order.title != \"\"",
        ..NOTHING
    },
    Kind {
        name: "resource and derive that know the platform",
        members: "  resource page = exactPage() as shape Page\n  derive phone = page.platform == \"ios\"\n  state held = false\n  action hold:\n    held = phone\n",
        owner: "      if §page.platform == \"ios\":\n        text \"Hold\"\n      text (§held ? \"1\" : \"2\")\n",
        reader: "      if §phone:\n        text \"Phone\"\n      if §page.platform == \"web\":\n        text \"Page\"\n",
        injects: &[("phone", "bool", "phone"), ("page", "Page", "page")],
        when: "§held",
        call: "§hold()",
        ..NOTHING
    },
    Kind {
        name: "mutation",
        members: "  state draft = \"\"\n  mutation saved as shape Saved\n  action save:\n    send saved = saveOrder(\"7\", draft)\n",
        owner: "      if pending(§saved):\n        text \"Saving\"\n      if failed(§saved):\n        text (failure(§saved)?.message ?? \"\")\n",
        reader: "      if {pending(desk.saved)|savedPending}:\n        text \"Saving\"\n      button \"Save\" press=§save\n",
        injects: &[
            ("save", "action()", "save"),
            ("savedPending", "bool", "pending(saved)"),
        ],
        when: "§draft != \"\"",
        call: "§save()",
        ..NOTHING
    },
    Kind {
        name: "action",
        members: "  state draft = \"\"\n  action edit(value: string):\n    draft = value\n  action clear:\n    edit(\"\")\n",
        owner: "      button \"Owner\" press=§clear\n      text §draft\n",
        reader: "      button \"Clear\" press=§clear\n",
        injects: &[("clear", "action()", "clear")],
        when: "§draft != \"\"",
        call: "§clear()",
        ..NOTHING
    },
    Kind {
        name: "state named like a host command",
        members: "  state ~focus = \"\"\n  action go(value: string):\n    ~focus = value\n    focus(\"field\")\n",
        owner: "      text §~focus\n      input value=\"\" id=\"field\" aria-label=\"Field\"\n",
        reader: "      text §~focus\n      button \"Go\" press=§go(\"a\")\n",
        injects: &[
            ("heldfocus", "string", "heldfocus"),
            ("go", "action(string)", "go"),
        ],
        when: "§~focus != \"\"",
        call: "§go(\"b\")",
        ..NOTHING
    },
    Kind {
        name: "derive named like a host command",
        members: "  state draft = \"\"\n  derive ~close = draft != \"\"\n  action go:\n    draft = \"a\"\n    close(\"sheet\")\n",
        owner: "      text (§~close ? \"a\" : \"b\")\n      dialog id=\"sheet\" aria-label=\"Sheet\":\n        text \"Sheet\"\n",
        reader: "      text (§~close ? \"a\" : \"b\")\n",
        injects: &[("heldclose", "bool", "heldclose")],
        when: "§~close",
        call: "§go()",
        ..NOTHING
    },
    Kind {
        name: "mutation named like a host command",
        members: "  state draft = \"\"\n  mutation ~load as shape Saved\n  action go:\n    send ~load = saveOrder(\"7\", draft)\n    focus(\"field\")\n",
        owner: "      if pending(§~load):\n        text \"Wait\"\n      input value=\"\" id=\"field\" aria-label=\"Field\"\n",
        reader: "      button \"Go\" press=§go\n",
        injects: &[("go", "action()", "go")],
        when: "§draft != \"\"",
        call: "§go()",
        ..NOTHING
    },
    Kind {
        name: "action named like a host command",
        members: "  state draft = \"\"\n  action focus(id: string):\n    draft = id\n  action go:\n    focus(\"field\")\n",
        owner: "      text §draft\n      input value=\"\" id=\"field\" aria-label=\"Field\"\n",
        reader: "      button \"Go\" press=§go\n",
        injects: &[("go", "action()", "go")],
        when: "§draft != \"\"",
        call: "§go()",
        ..NOTHING
    },
    Kind {
        name: "action named like a host command, called by nobody",
        members: "  state draft = \"\"\n  action ~focus(id: string):\n    draft = id\n",
        owner: "      text §draft\n",
        reader: "      button \"Go\" press=§~focus(\"a\")\n",
        injects: &[("heldfocus", "action(string)", "heldfocus")],
        when: "§draft != \"\"",
        ..NOTHING
    },
    Kind {
        name: "task",
        members: "  state beats = 0\n  derive quick = beats < 3\n  action beat:\n    beats = beats + 1\n  task clock mount:\n    every(1s, beat)\n  task late when quick key=beats:\n    after(beats * 100, beat)\n",
        owner: "      text `${§beats}`\n",
        reader: "      button `${§beats}` press=§beat\n",
        injects: &[("beats", "number", "beats"), ("beat", "action()", "beat")],
        when: "§beats > 1",
        call: "§beat()",
        ..NOTHING
    },
    Kind {
        name: "task beside a request",
        members: "  state beats = 0\n  resource order = getOrder(\"7\") as shape Order else empty()\n  action beat:\n    beats = beats + 1\n    refresh order\n  task clock when beats < 9 && !pending(order):\n    after(1s, beat)\n",
        owner: "      text `${§beats} ${§order.title}`\n",
        reader: "      text §order.title\n",
        injects: &[("beat", "action()", "beat"), ("order", "Order", "order")],
        when: "§beats > 1",
        call: "§beat()",
        ..NOTHING
    },
    Kind {
        name: "task that stands on the change of a value",
        members: "  state draft = \"\"\n  state seen = 0\n  action edit(value: string):\n    draft = value\n  action note:\n    seen = seen + 1\n  task look key=draft:\n    change(note)\n",
        owner: "      text `${§seen}`\n",
        reader: "      input value=§draft input=§edit aria-label=\"Draft\"\n",
        injects: &[
            ("draft", "string", "draft"),
            ("edit", "action(string)", "edit"),
        ],
        when: "§seen > 1",
        call: "§edit(\"b\")",
        ..NOTHING
    },
    Kind {
        name: "state that persists",
        members: "  state draft = \"a\" persist\n  action edit(value: string):\n    draft = value\n  action clear:\n    forget draft\n",
        owner: "      text §draft\n      button \"Clear\" press=§clear\n",
        reader: "      input value=§draft input=§edit aria-label=\"Draft\"\n",
        injects: &[
            ("draft", "string", "draft"),
            ("edit", "action(string)", "edit"),
        ],
        when: "§draft != \"\"",
        call: "§clear()",
        kept: true,
        ..NOTHING
    },
    Kind {
        name: "state of a window",
        members: "  state picked: string[] = [] restore\n  action pick(id: string):\n    picked = [id]\n  action clear:\n    forget picked\n",
        owner: "      text `${§picked.length}`\n",
        reader: "      button \"Pick\" press=§pick(\"a\")\n",
        injects: &[("pick", "action(string)", "pick")],
        when: "§picked.length > 0",
        call: "§clear()",
        kept: true,
        ..NOTHING
    },
    Kind {
        name: "store that owns a store",
        members: "  state draft = \"a\"\n  {store inner = Inner(draft)|state count: number where 0..10 = 1\n  derive long = draft.length > count\n  resource page = getText(draft) as shape string else empty()\n  mutation stored as shape Saved refreshes page\n  action put(to: number where 0..10):\n    count = to\n  action keep:\n    send stored = saveOrder(\"7\", draft)\n  task beat when long:\n    every(1s, keep)}\n  derive line = `${{inner.count|count}} ${{inner.page|page}}`\n  action go:\n    draft = \"b\"\n    {inner.put(2)|put(2)}\n    {inner.keep()|keep()}\n",
        below: "store Inner(draft: string):\n  state count: number where 0..10 = 1\n  derive long = draft.length > count\n  resource page = getText(draft) as shape string else empty()\n  mutation stored as shape Saved refreshes page\n  action put(to: number where 0..10):\n    count = to\n  action keep:\n    send stored = saveOrder(\"7\", draft)\n  task beat when long:\n    every(1s, keep)\n",
        owner: "      text §line\n",
        reader: "      text §draft\n      button §line press=§go\n",
        injects: &[
            ("draft", "string", "draft"),
            ("line", "string", "line"),
            ("go", "action()", "go"),
        ],
        when: "§draft != \"\"",
        call: "§go()",
        ..NOTHING
    },
    Kind {
        name: "call of an inner store outside its where",
        members: "  {store inner = Inner(\"a\")|state count: number where 0..10 = 1\n  action put(to: number where 0..10):\n    count = to}\n  action go:\n    {inner.put(11)|put(11)}\n",
        below: "store Inner(draft: string):\n  state count: number where 0..10 = 1\n  action put(to: number where 0..10):\n    count = to\n",
        ..NOTHING
    },
];

/// Where the component with the members stands.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Place {
    Root,
    Screen,
    /// The root draws it.
    Child,
    /// The root draws it under an `if`.
    Arm,
    /// The root draws one for each key.
    Row,
}

/// The uses whose forms can differ with the place, for a component that is no screen.
const INSIDE: &[Use] = &[
    Use::Owner,
    Use::Inject,
    Use::ReaderCall,
    Use::Call,
    Use::Task,
    Use::Preview,
];

#[derive(Debug, Clone, Copy, PartialEq)]
enum Use {
    /// The owner reads the member.
    Owner,
    /// A component below it reads the member through `inject:`.
    Inject,
    /// That component also calls an action of the store, from its view and its own action.
    ReaderCall,
    /// It reads the member in the program for the web alone.
    Web,
    /// No component owns the store. By hand, no component shows the one with the members.
    Unowned,
    /// The same calls, where the owner reads the member and calls the action for iOS alone.
    OwnerArm,
    /// The same, where the component below it does so for iOS alone.
    ReaderArm,
    /// The owner's own action calls the store's.
    Call,
    /// A task of the owner waits for the member and calls the store's action.
    Task,
    /// A route's guard reads the member beside a binder named like the store.
    Guard,
    /// Other files declare the store and the reader.
    Files,
    /// The owner has a `members` line with members of each kind above the store.
    MembersBefore,
    /// The same line below the store.
    MembersAfter,
    /// `assert Owner():` reads the member and runs the store's action.
    Assert,
    /// A preview shows the owner.
    Preview,
    /// Every `preview` is verified.
    Previews,
    /// The reader takes `style: sizing?`, and the owner is shown by the app and by a preview.
    Sizing,
}

const USES: &[Use] = &[
    Use::Owner,
    Use::Inject,
    Use::ReaderCall,
    Use::Web,
    Use::Unowned,
    Use::OwnerArm,
    Use::ReaderArm,
    Use::Call,
    Use::Task,
    Use::Guard,
    Use::Files,
    Use::MembersBefore,
    Use::MembersAfter,
    Use::Assert,
    Use::Preview,
    Use::Previews,
    Use::Sizing,
];

const DATA: &str = r#"type Page = { platform: string }
type Order = { id: string, title: string }
type Saved = { id: string }
"#;

const SOURCES: &str = r#"source getOrder(id: string) -> Order:
  url "https://api.example/orders/{id}"
source getText(id: string) -> string:
  url "https://api.example/texts/{id}"
source saveOrder(id: string, title: string) -> Saved:
  method "POST"
  url "https://api.example/orders/{id}"
  body json
"#;

/// Members of each kind, which no store is part of.
const MORE: &str = "members Screen\n  state more = \"m\"\n  derive moreLong = more.length > 3\n  resource moreText = getText(more) as shape string else empty()\n  mutation moreSaved as shape string\n  action moreEdit(value: string):\n    more = value\n";

/// Reads the status of the request that it is given.
const SHOW: &str = "component Show(order: Order):\n  view:\n    column:\n      text order.title\n      if pending(order):\n        text \"Wait\"\n";

/// `lines` of a view for iOS alone.
fn for_ios(lines: &str) -> String {
    let lines = lines.lines().map(|line| format!("  {line}\n"));
    format!(
        "      if device.platform == \"ios\":\n{}",
        lines.collect::<String>()
    )
}

/// The action that `kind` calls, as a component by hand injects it.
fn called(kind: &Kind) -> Option<(&'static str, &'static str)> {
    let (name, args) = kind.call.strip_prefix('§')?.split_once('(')?;
    let ty = match args.as_bytes()[0] {
        b')' => "action()",
        b'"' => "action(string)",
        _ => "action(number)",
    };
    Some((name, ty))
}

fn form(text: &str, by_hand: bool) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find(['§', '~', '{']) {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some(after) = rest.strip_prefix('~') {
            out.push_str(if by_hand { "held" } else { "" });
            rest = after;
            continue;
        }
        if let Some(after) = rest.strip_prefix('§') {
            out.push_str(if by_hand { "" } else { "desk." });
            rest = after;
            continue;
        }
        let pair = rest.find('}').map(|end| &rest[1..end]);
        match pair.and_then(|pair| Some((pair, pair.split_once('|')?))) {
            Some((pair, (store, hand))) => {
                out.push_str(if by_hand { hand } else { store });
                rest = &rest[pair.len() + 2..];
            }
            None => {
                out.push('{');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

/// The files of an app whose component at `place` owns the members.
fn app(kind: &Kind, used: Use, place: Place, by_hand: bool) -> Vec<(&'static str, String)> {
    let screen = place == Place::Screen;
    let arm = matches!(used, Use::OwnerArm | Use::ReaderArm);
    let calls_below = arm || used == Use::ReaderCall;
    let mut injects = kind.injects.to_vec();
    if calls_below {
        let missing = called(kind).filter(|(name, _)| injects.iter().all(|(n, ..)| n != name));
        injects.extend(missing.map(|(name, ty)| (name, ty, name)));
    }
    let more = matches!(used, Use::MembersBefore | Use::MembersAfter);
    let line = if more {
        "  members \"./more.contract\"\n"
    } else {
        ""
    };
    let members = match by_hand {
        true => kind.members.to_owned(),
        false => "  store desk = Desk()\n".to_owned(),
    };
    let members = match used {
        Use::MembersBefore => format!("{line}{members}"),
        _ => format!("{members}{line}"),
    };
    let reads = !matches!(used, Use::Owner | Use::Guard | Use::Assert | Use::Unowned);
    let provide = match (reads, by_hand) {
        (false, _) => String::new(),
        (true, false) => "  provide:\n    desk\n".into(),
        (true, true) if injects.is_empty() => String::new(),
        (true, true) => {
            let lines = injects.iter().map(|(n, _, value)| match n == value {
                true => format!("    {n}\n"),
                false => format!("    {n} = {value}\n"),
            });
            format!("  provide:\n{}", lines.collect::<String>())
        }
    };
    let calls = match used {
        Use::Call => format!(
            "  state ticks = 0\n  state ran = false\n  action run:\n    ticks = ticks + 1\n    {}\n",
            kind.call
        ),
        Use::Task => format!(
            "  state ticks = 0\n  state ran = false\n  task tick when {}:\n    after(1s, run)\n  action run:\n    {}\n",
            kind.when, kind.call
        ),
        _ => String::new(),
    };
    let press = match called(kind) {
        Some(_) => format!("      button \"Call\" press={}\n", kind.call),
        None => String::new(),
    };
    let shown_by_owner = match used {
        Use::OwnerArm => for_ios(&format!("{}{press}", kind.owner)),
        _ => kind.owner.to_owned(),
    };
    let page = match used {
        Use::OwnerArm => "  resource device = exactPage() as shape Page\n",
        _ => "",
    };
    let pressed = match used {
        Use::Call | Use::Task => "      button `${ticks}` press=run\n",
        _ => "",
    };
    let extra = if more { "      text moreText\n" } else { "" };
    let reader_use = match (reads, used) {
        (false, _) => "",
        (_, Use::Sizing) => "      Reader(style=[wide])\n",
        _ => "      Reader()\n",
    };
    let owner = format!(
        "component Screen:\n{members}{page}{calls}{provide}  view:\n    column:\n{shown_by_owner}{extra}{pressed}{reader_use}"
    );
    let owner = match (used, by_hand) {
        (Use::Unowned, true) => format!(
            "component App:\n  view:\n    text \"x\"\n\n{}",
            owner.replace("Screen", "Desk")
        ),
        (Use::Unowned, false) => "component App:\n  view:\n    text \"x\"\n".into(),
        _ => owner,
    };
    let owner = match place {
        Place::Root => owner.replace("Screen", "App"),
        _ => owner,
    };
    let inject = match by_hand {
        false => "  inject:\n    desk: Desk\n".to_owned(),
        true if injects.is_empty() => String::new(),
        true => {
            let lines = (injects.iter()).map(|(n, ty, _)| format!("    {n}: {ty}\n"));
            format!("  inject:\n{}", lines.collect::<String>())
        }
    };
    let (props, column) = match used {
        Use::Sizing => (
            "  props:\n    style: sizing?\n",
            "    column style=[style]:\n",
        ),
        _ => ("", "    column:\n"),
    };
    let below = match calls_below {
        true => format!(
            "  state ran = false\n  action run:\n    ran = true\n    {}\n",
            kind.call
        ),
        false => String::new(),
    };
    let reader_view = match calls_below {
        true => format!("{}{press}      button \"Run\" press=run\n", kind.reader),
        false => kind.reader.to_owned(),
    };
    let (below, reader_view) = match used {
        Use::ReaderArm => (
            format!("  resource device = exactPage() as shape Page\n{below}"),
            for_ios(&reader_view),
        ),
        _ => (below, reader_view),
    };
    let reader = format!("component Reader:\n{props}{inject}{below}  view:\n{column}{reader_view}");
    let reader = if reads { reader } else { String::new() };
    let show = kind.owner.contains("Show(");
    let reader = format!("{reader}\n{}", if show { SHOW } else { "" });
    let store = format!("store Desk():\n{}\n{}", kind.members, kind.below);
    let store = if by_hand { String::new() } else { store };
    let routes = match (used, screen) {
        (Use::Guard, _) => {
            let guard = format!(
                "[Item(ready=true)].some(desk => desk.ready) && ({})",
                kind.when
            );
            format!(
                "type Item = {{ ready: bool }}\n\nroutes nav:\n  home \"/\" Home\n  far \"/far\" Home\n    when {guard} else redirect home\n"
            )
        }
        (_, true) => "routes nav:\n  home \"/\" Home\n  order \"/order\" Screen\n".into(),
        _ => String::new(),
    };
    let home = "component Home:\n  view:\n    text \"Home\"\n";
    let pages = match (used, screen) {
        (Use::Guard, _) => home.to_owned(),
        (_, true) => format!("component App:\n  view:\n    main:\n      outlet\n\n{home}"),
        _ => match place {
            Place::Child => "component App:\n  view:\n    column:\n      Screen()\n".into(),
            Place::Arm => "component App:\n  state open = true\n  action turn:\n    open = !open\n  view:\n    column:\n      button \"Turn\" press=turn\n      if open:\n        Screen()\n".into(),
            Place::Row => "component App:\n  state ids = [\"a\", \"b\"]\n  action turn:\n    ids = [\"b\", \"a\"]\n  view:\n    column:\n      button \"Turn\" press=turn\n      for id in ids key=id:\n        Screen()\n".into(),
            _ => String::new(),
        },
    };
    let owner = match used {
        Use::Guard => format!("{owner}      main:\n        outlet\n"),
        _ => owner,
    };
    let owner = if place != Place::Root {
        format!("{pages}\n{owner}")
    } else {
        format!("{owner}\n{pages}")
    };
    let shown = match place {
        Place::Root => "App",
        _ => "Screen",
    };
    let tail = match used {
        Use::Preview | Use::Previews | Use::Sizing => format!("preview \"Shown\":\n  {shown}()\n"),
        Use::Assert if kind.call == NOTHING.call => {
            format!(
                "assert {shown}():\n  expect ({}) == ({})\n",
                kind.when, kind.when
            )
        }
        Use::Assert => format!(
            "assert {shown}():\n  do {}\n  expect {}\n",
            kind.call, kind.when
        ),
        _ => String::new(),
    };
    let style = match used {
        Use::Sizing => "style wide:\n  width=200px\n\n",
        _ => "",
    };
    let mut files = match used {
        Use::Files => {
            let uses = match by_hand {
                true => "use Order, Saved, Page, Reader from \"./desk.contract\"\n",
                false => "use Order, Saved, Page, Reader, Desk from \"./desk.contract\"\n",
            };
            let uses = match show {
                true => uses.replace("Reader", "Reader, Show"),
                false => uses.to_owned(),
            };
            vec![
                (
                    "app.contract",
                    format!("{uses}\n{SOURCES}\n{routes}\n{owner}\n{tail}"),
                ),
                ("desk.contract", format!("{DATA}\n{store}\n{reader}")),
            ]
        }
        _ => vec![(
            "app.contract",
            format!("{DATA}{SOURCES}\n{style}{routes}\n{owner}\n{reader}\n{store}\n{tail}"),
        )],
    };
    if more {
        files.push(("more.contract", MORE.replace("Screen", shown)));
    }
    files
        .iter()
        .map(|(name, text)| (*name, form(text, by_hand)))
        .collect()
}

/// Leave out the places of a report's diagnostics, and the names in their messages.
fn without_places(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(fields) => {
            fields.retain(|name, _| !["line", "col", "message"].contains(&name.as_str()));
            fields.values_mut().for_each(without_places);
        }
        serde_json::Value::Array(items) => items.iter_mut().for_each(without_places),
        _ => {}
    }
}

/// The plan, or the diagnostics with the text of their lines, with names as they are by hand.
fn outcome(files: &[(&'static str, String)], used: Use) -> Result<String, String> {
    let texts: Vec<_> = files
        .iter()
        .map(|(name, text)| (*name, text.as_str()))
        .collect();
    let root = Folder::app(&texts);
    let plain = |text: &str| {
        text.replace("desk.inner.", "")
            .replace("inner.", "")
            .replace("desk.focus", "heldfocus")
            .replace("desk.close", "heldclose")
            .replace("desk.load", "heldload")
            .replace("desk.", "")
            .replace("saved:pending", "savedPending")
            .replace("order:pending", "waits")
    };
    let refused = |e: &contract::CompileError| {
        assert_store_line(&texts, e);
        let of = e.file.as_ref().and_then(|f| f.file_name()?.to_str());
        let (_, text) = files
            .iter()
            .find(|(name, _)| Some(*name) == of)
            .unwrap_or(&files[0]);
        let line = text
            .lines()
            .nth((e.span.line as usize).saturating_sub(1))
            .unwrap_or("");
        format!("{} at `{}`", e.id, plain(line.trim()))
    };
    match used {
        Use::Previews => {
            let report = contract::verify_previews_path_json(&root, None, None)
                .map_err(|e| refused(&e[0]))?;
            let mut report = report;
            without_places(&mut report);
            let shown = plain(&report.to_string());
            match report["ok"] == true {
                true => Ok(shown),
                false => Err(shown),
            }
        }
        Use::Preview => {
            let mut session = contract::CompileSession::new();
            let built = session.compile_dev_preview(&root, "macos", "Shown");
            let contract::PortCompiled::Ordinary(plan, _) = built.map_err(|e| refused(&e[0]))?
            else {
                panic!("an app without a collection")
            };
            Ok(plain(&format!("{plan:#?}")))
        }
        Use::Web | Use::OwnerArm | Use::ReaderArm => {
            let mut session = contract::CompileSession::for_target(None);
            let built = session.compile_path_ported(&root);
            let contract::PortCompiled::Ordinary(plan, _) = built.map_err(|e| refused(&e[0]))?
            else {
                panic!("an app without a collection")
            };
            Ok(plain(&format!("{plan:#?}")))
        }
        _ => contract::compile_path(Path::new(&*root))
            .map(|plan| plain(&format!("{plan:#?}")))
            .map_err(|e| refused(&e)),
    }
}

/// Every cell of `uses` whose two forms differ, with the first difference.
fn compare(place: Place, uses: &[Use]) {
    let mut differ = Vec::new();
    let mut refused = Vec::new();
    let mut cells = 0;
    for kind in KINDS {
        for &used in uses {
            cells += 1;
            let cell = format!("{}, {used:?}, {place:?}", kind.name);
            let [store, mut hand] =
                [false, true].map(|by_hand| outcome(&app(kind, used, place, by_hand), used));
            // A store that nobody owns leaves nothing in the plan. A component that nobody
            // shows leaves the name of its read of the page. Its state that is kept is refused,
            // and a store could still have the root as its owner.
            let placed = kind.kept
                && hand
                    .as_ref()
                    .is_err_and(|e| e.starts_with("type-persist-child"));
            if used == Use::Unowned && (hand.is_ok() || placed) {
                hand = outcome(&app(&NOTHING, used, place, true), used);
            }
            if let Err(hand) = &hand {
                refused.push(format!("{cell}: {hand}"));
            }
            if kind.bounded && matches!(used, Use::ReaderCall | Use::ReaderArm) {
                let refusal = "type-refinement-violated at `put(11)`".to_owned();
                if store != Err(refusal) {
                    differ.push(format!("{cell}\n    store: {store:.200?}"));
                }
                continue;
            }
            let provided = matches!(used, Use::ReaderCall | Use::OwnerArm | Use::ReaderArm);
            if let Some(members) = kind.unbounded.filter(|_| provided) {
                if hand != Err("type-refinement-unproved at `put`".to_owned()) {
                    differ.push(format!("{cell}\n    hand: {hand:.200?}"));
                }
                hand = outcome(&app(&Kind { members, ..*kind }, used, place, true), used);
            }
            let alike = kind.alike && used != Use::Owner && store.is_ok() && hand.is_ok();
            if store == hand || alike {
                continue;
            }
            let (Ok(a) | Err(a), Ok(b) | Err(b)) = (&store, &hand);
            let first = a.lines().zip(b.lines()).find(|(a, b)| a != b);
            let (a, b) = first.unwrap_or(("(length)", ""));
            differ.push(format!(
                "{cell}\n    store: {}\n    hand:  {}",
                a.trim(),
                b.trim()
            ));
        }
    }
    if std::env::var_os("STORES_TABLE").is_some() {
        eprintln!("{} refused by hand:\n{}", refused.len(), refused.join("\n"));
    }
    assert!(
        differ.is_empty(),
        "{} of {cells} cells differ:\n{}",
        differ.len(),
        differ.join("\n")
    );
}

#[test]
fn a_store_in_the_root_and_its_members_by_hand_are_one_program() {
    compare(Place::Root, USES);
}

#[test]
fn a_store_on_a_screen_and_its_members_by_hand_are_one_program() {
    // A guard reads the root alone, and what nobody owns stands in neither.
    let uses = (USES.iter().copied()).filter(|used| !matches!(used, Use::Guard | Use::Unowned));
    compare(Place::Screen, &uses.collect::<Vec<_>>());
}

#[test]
fn a_store_in_a_component_and_its_members_by_hand_are_one_program() {
    compare(Place::Child, INSIDE);
}

#[test]
fn a_store_under_an_if_and_its_members_by_hand_are_one_program() {
    compare(Place::Arm, INSIDE);
}

#[test]
fn a_store_in_a_row_and_its_members_by_hand_are_one_program() {
    compare(Place::Row, INSIDE);
}
