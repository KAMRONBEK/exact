//! Browser modules for server-driven screens and widgets (LLP 1210.000 D3, D5, D7).
#![forbid(unsafe_code)]

/// Chunk 1 — Shared SDUI Host Core (`<= 4.5 KiB Br`).
pub const HOST_CORE_MJS: &str = include_str!("host-core.mjs");

/// Chunk 2 — Lazy Reactive `WidgetCellGraph` Evaluator (`<= 1.8 KiB Br`).
pub const CELL_GRAPH_MJS: &str = include_str!("cell-graph.mjs");

/// Lazy `<math>` Leaf Renderer (`<= 1.2 KiB Br`, closed MathML Core allow-list).
pub const MATH_MJS: &str = include_str!("math.mjs");

/// Lazy `<diagram>` Leaf Renderer (`<= 1.2 KiB Br`, hardened 11+4 SVG + native HTML labels).
pub const DIAGRAM_MJS: &str = include_str!("diagram.mjs");

/// Opt-in SDUI surface auto-hydrator (0 B on non-SDUI apps).
pub const SURFACE_HOST_MJS: &str = include_str!("surface-host.mjs");

/// External streaming slot-swapper & early-island bootstrap (`<= 512 B Br`).
pub const EXACT_STREAM_MJS: &str = include_str!("exact-stream.mjs");

/// Tier 2b hardened iframe bridge (`<= 0.4 KiB Br` = `410 B`).
pub const WEBVIEW_BRIDGE_MJS: &str = include_str!("webview-bridge.mjs");

/// Strips line comments, blank lines, and redundant inter-token whitespace outside
/// string/regex literals from a published ES module chunk before Brotli compression.
/// Operates on Unicode scalar values (`char`) so multibyte UTF-8 literals (e.g., `—`, `€`)
/// are preserved verbatim without Latin-1 corruption (`LLP 1222.002`).
pub fn emit_module_js(source: &str) -> String {
    let mut out = String::with_capacity(source.len());
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        let ident = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '$');
        let mut chars = trimmed.chars().peekable();
        while let Some(c) = chars.next() {
            if c == ' ' {
                if out.ends_with(ident) && chars.peek().copied().is_some_and(ident) {
                    out.push(c);
                }
                continue;
            }
            let regex = c == '/'
                && (out.is_empty()
                    || out.ends_with(['(', ',', '=', ':', '?', '!', '&', '|', ';', '{']));
            out.push(c);
            if regex || matches!(c, '"' | '\'' | '`') {
                while let Some(next) = chars.next() {
                    out.push(next);
                    if next == '\\' {
                        out.extend(chars.next());
                    } else if next == c {
                        break;
                    }
                }
            }
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod node;

#[test]
fn seeded_exact_stream_handles_null_body_early_swap_cold_doors_and_island_import() {
    let script = r#"
import { startStream } from "./src/exact-stream.mjs";

// Simulate cached <head> async module execution while document.body === null!
const templates = [];
const slots = new Map();
const islands = [];
let observerCb = null;
let disconnected = false;
let domReadyCb = null;

class MockObserver {
  constructor(cb) { observerCb = cb; }
  observe(target, opts) {
    if (target !== doc.documentElement) throw new Error("Must observe document.documentElement!");
    if (!opts.childList || !opts.subtree) throw new Error("Must observe childList+subtree!");
  }
  disconnect() { disconnected = true; }
}

const doc = {
  body: null,
  readyState: "loading",
  defaultView: { MutationObserver: MockObserver },
  documentElement: {
    querySelectorAll(sel) {
      if (sel === "template[data-exact-swap]") return templates.slice();
      if (sel === "[data-exact-island]") return islands.slice();
      return [];
    },
    querySelector(sel) {
      const m = /^exact-slot\[data-exact-slot="(.+)"\]$/.exec(sel);
      return m ? (slots.get(m[1]) || null) : null;
    },
  },
  addEventListener(ev, fn) { if (ev === "DOMContentLoaded") domReadyCb = fn; },
};

const mountedIslands = [];
const ctl = startStream(doc, async (spec) => ({
  mount(el, coldLog) { mountedIslands.push({ spec, coldLog }); }
}));

// Stream arrives while HTTP stream is STILL open (readyState === "loading")!
const slot = {
  _log: [["click", "early-tap"]],
  replaced: null,
  replaceChildren(frag) { this.replaced = frag; },
};
slots.set("feed", slot);
const tpl = {
  getAttribute: () => "feed",
  content: { cloneNode: () => ({ nodeType: "fragment", text: "Live feed items" }) },
  remove() { const i = templates.indexOf(this); if (i >= 0) templates.splice(i, 1); },
};
templates.push(tpl);
const islandEl = {
  dataset: {},
  _coldLog: [["input", "typed-before-hydrate"]],
  getAttribute: () => "exact-island/composer",
};
islands.push(islandEl);

// MutationObserver fires while HTTP stream is still open.
observerCb();
await new Promise((r) => setTimeout(r, 10));

if (!slot.replaced || slot.replaced.text !== "Live feed items") throw new Error("Slot did not swap while streaming");
if (templates.length !== 0) throw new Error("Template not removed after swap");
if (!slot._coldLog || slot._coldLog.length !== 1 || slot._log !== null) throw new Error("cold_doors handoff failed");
if (mountedIslands.length !== 1 || mountedIslands[0].spec !== "exact-island/composer") throw new Error("Early island did not mount");
if (mountedIslands[0].coldLog.length !== 1) throw new Error("Island did not receive cold_doors log");
if (disconnected) throw new Error("Observer disconnected before DOMContentLoaded");

domReadyCb();
if (!disconnected) throw new Error("Observer did not disconnect on DOMContentLoaded");
console.log("OK");
"#;
    node::run_at(env!("CARGO_MANIFEST_DIR"), script);
}

#[test]
fn seeded_webview_bridge_rejects_spoofed_messages_same_origin_and_resize_loops() {
    let emitted = emit_module_js(WEBVIEW_BRIDGE_MJS);
    for banned in [
        "allow-same-origin",
        "allow-top-navigation",
        "srcdoc",
        "innerHTML",
        "eval(",
    ] {
        assert!(
            !emitted.contains(banned),
            "webview-bridge.mjs must never emit `{banned}`"
        );
    }

    let script = r#"
import { mountBridge } from "./src/webview-bridge.mjs";

// Seeded same-origin or blob: sandbox origin must fail closed.
const dummyDoc = {
  createElement(tag) {
    return {
      tag, attrs: {}, style: {}, contentWindow: { id: "real-iframe" },
      setAttribute(k, v) { this.attrs[k] = v; },
      appendChild() {},
    };
  },
};
const listeners = [];
const win = {
  innerHeight: 1000,
  addEventListener(ev, fn) { listeners.push(fn); },
  removeEventListener() {},
};

for (const bad of ["https://app.example", "blob:https://sandbox.app.example/1", "about:blank", "http://sandbox.app.example"]) {
  let refused = false;
  try {
    mountBridge(dummyDoc, win, dummyDoc.createElement("div"), {
      parent: "https://app.example",
      origin: bad,
      id: "a1",
    });
  } catch (e) { refused = e.message === "origin"; }
  if (!refused) throw new Error(`Expected origin error for ${bad}`);
}

let t = 1000;
const received = [];
const iframe = mountBridge(dummyDoc, win, dummyDoc.createElement("div"), {
  parent: "https://app.example",
  origin: "https://sandbox.app.example",
  id: "sim1",
  actions: ["submit_answer"],
  now: () => t,
  on: (a, p) => received.push([a, p]),
});

// Verify hardened iframe attributes.
if (iframe.sandbox !== "allow-scripts") throw new Error("Bad sandbox attr");
if (iframe.referrerPolicy !== "no-referrer") throw new Error("Bad referrerpolicy");
if (iframe.allow !== "") throw new Error("Bad allow attr");

const onMsg = listeners[listeners.length - 1];
// Seeded postMessage spoofing (wrong e.source even with origin="null") must be ignored!
onMsg({ source: { id: "attacker" }, origin: "null", data: { t: "e", a: "submit_answer", g: true, p: { x: 1 } } });
// Seeded non-gesture on-mount/timer event must be ignored!
onMsg({ source: iframe.contentWindow, data: { t: "e", a: "submit_answer", g: false, p: { x: 2 } } });
// Seeded > 4 KiB payload must be ignored!
onMsg({ source: iframe.contentWindow, data: { t: "e", a: "submit_answer", g: true, p: { big: "a".repeat(5000) } } });
// Seeded disallowed action must be ignored!
onMsg({ source: iframe.contentWindow, data: { t: "e", a: "steal_cookie", g: true, p: {} } });
if (received.length !== 0) throw new Error(`Blocked events leaked: ${JSON.stringify(received)}`);

// Valid gesture-gated <= 4 KiB allowed event succeeds!
onMsg({ source: iframe.contentWindow, data: { t: "e", a: "submit_answer", g: true, p: { ok: 1 } } });
if (received.length !== 1) throw new Error("Valid event did not arrive");

// Unbounded resize loop: clamped strictly to <= 60% viewport (600px) and debounced (< 100 ms ignored)!
onMsg({ source: iframe.contentWindow, data: { t: "r", h: 99999 } });
if (iframe.style.height !== "600px") throw new Error(`Height not clamped to 60%: ${iframe.style.height}`);
t += 20;
onMsg({ source: iframe.contentWindow, data: { t: "r", h: 200 } });
if (iframe.style.height !== "600px") throw new Error("Resize debounce did not suppress rapid loop");
t += 120;
onMsg({ source: iframe.contentWindow, data: { t: "r", h: 250 } });
if (iframe.style.height !== "250px") throw new Error("Debounced resize after 120ms failed");
console.log("OK");
"#;
    node::run_at(env!("CARGO_MANIFEST_DIR"), script);
}
