// The app of the client tests, and its builds for the web.
import { expect } from 'bun:test';
import { join } from 'node:path';
import { webPublisher } from './browser.mjs';

export const CONTRACT = `routes nav:
  home "/" Home
  detail "/detail/:id" Detail

component App:
  state ratio = 0
  state asked = 0
  resource items = list() as shape string else empty()
  resource other = plain(asked) as shape string else empty()
  mutation saved as shape string refreshes items
  mutation held as shape string
  action follow(url: string):
    nav = go(nav, url)
  action save(text: string):
    send saved = add(text)
  action wait:
    send held = hold()
  action leave:
    nav = reset(nav, path("home"))
    send saved = add("after")
  action ask:
    asked = asked + 1
  action refuse:
    nav = reset(nav, path("home"))
    send saved = add("refused")
    ratio = 1 / 0
  view:
    main navigationKey=\`\${top(nav).id}\` navigate=follow:
      text items testId="items"
      text other testId="other"
      text (match saved { case some(s) => s, case none => "" }) testId="saved"
      match failure(held):
        some(f):
          text f.message testId="held"
        none:
          text "waiting"
      button "Save" press=save("milk")
      button "Wait" press=wait
      button "Later" press=save("later")
      button "Every" press=save("every")
      button "Connect" press=save("connect")
      button "Elsewhere" press=save("elsewhere")
      button "Leave" press=leave
      button "Refuse" press=refuse
      button "Ask" press=ask
      outlet

component Home:
  view:
    link "Open" href=path("detail", "7")

component Detail:
  props:
    id: string
  view:
    text id testId="detail"
`;

export const source = port => `export const grants = "net.websocket ws://127.0.0.1:${port}"
type Row = { readonly text: string }
const store: Row[] = []
let socket: WebSocket | undefined
let retry: ReturnType<typeof setTimeout> | undefined
let drops = 0

function connect(url: string) {
  socket = new WebSocket(url, "v1")
  socket.onopen = () => socket?.send("hello " + drops)
  socket.onmessage = ({ data }) => { store.push({ text: String(data) }) }
  socket.addEventListener("error", (event) => { store.push({ text: (event as unknown as { message: string }).message }) })
  socket.onclose = ({ code }) => {
    store.push({ text: "closed " + code })
    if (drops++ < 5) retry = setTimeout(() => connect(url), 20)
  }
}

export function add(text: string): string {
  if (text === "later") retry = setTimeout((word: string) => { throw new Error(word) }, 300, "a retired timer ran")
  else if (text === "every") setInterval(() => { store.push({ text: "tick" }) }, 20)
  else if (text === "connect") connect("ws://127.0.0.1:${port}/feed")
  else if (text === "elsewhere") { drops = 9; connect("ws://localhost:${port}/feed") }
  else store.push({ text })
  return text
}
export function list(): string { return store.map((row) => row.text).join(",") }
export function hold(): Promise<string> { return new Promise(() => {}) }

let calls = 0
export function plain(asked: number): string {
  calls++
  try { setTimeout(() => {}, 0); return "a timer" } catch (error) { return asked + " " + calls + " " + (error as Error).name }
}
`;

export function build(dir, ...flags) {
  const run = Bun.spawnSync([webPublisher(process.env.EXACT_BIN), '--static-web', 'build', dir, '--out', join(dir, 'site'), ...flags]);
  return { ok: run.exitCode === 0, text: run.stdout.toString() + run.stderr.toString(), site: join(dir, 'site') };
}

export function published(dir, ...flags) {
  const out = build(dir, ...flags);
  expect(out.ok, out.text).toBe(true);
  return out.site;
}
