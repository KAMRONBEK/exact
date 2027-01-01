// The globals of a dataActor source. The bundler binds each free name to its export here and
// drops the ones that no module reads. The host keeps the time and the connections.
// Admission refuses the names themselves, so a binding here has another one.
const waiting = /* @__PURE__ */ new Map(), sockets = /* @__PURE__ */ new Map()

function ask(name, call, ...args) {
  const reply = typeof __exact_turn_host === "function" ? __exact_turn_host("@actor." + call, ...args) : undefined
  if (reply === undefined) {
    throw new ReferenceError(`${name} is available only inside a source that app.json lists in dataActor`)
  }
  return reply
}

// A due timer, or an event of the socket with this number.
function run(id, data, kind, code) {
  if (kind) return sockets.get(id)?.(kind, data, code)
  const timer = waiting.get(id)
  if (!timer) return
  if (!timer.repeats) waiting.delete(id)
  timer.callback(...timer.args)
}

function set(name, callback, delay, repeats, args) {
  if (typeof callback !== "function") throw new TypeError(`${name} requires a function`)
  const id = ask(name, "set", delay | 0, repeats, run)
  waiting.set(id, { callback, repeats, args })
  return id
}

function stop(id) {
  id = Number(id)
  if (waiting.delete(id)) ask("clearTimeout", "clear", id)
}

function startTimeout(callback, delay, ...args) {
  return set("setTimeout", callback, delay, false, args)
}
function startInterval(callback, delay, ...args) {
  return set("setInterval", callback, delay, true, args)
}

const CONNECTING = 0, OPEN = 1, CLOSING = 2, CLOSED = 3

/** The number that the host gave each socket, or `false` for one without a grant. */
const numbers = /* @__PURE__ */ new WeakMap()

// Fields and private names would be lowered to helpers that admission refuses.
// https://websockets.spec.whatwg.org/#the-websocket-interface
class Socket extends EventTarget {
  static get CONNECTING() { return CONNECTING }
  static get OPEN() { return OPEN }
  static get CLOSING() { return CLOSING }
  static get CLOSED() { return CLOSED }
  get CONNECTING() { return CONNECTING }
  get OPEN() { return OPEN }
  get CLOSING() { return CLOSING }
  get CLOSED() { return CLOSED }

  constructor(url, protocols = []) {
    super()
    const address = addressOf(url)
    const names = typeof protocols === "string" ? [protocols] : [...protocols].map(String)
    if (names.some(name => !/^[!#$%&'*+\-.^_`|~\w]+$/.test(name)) || new Set(names).size < names.length) {
      throw new DOMException("WebSocket protocols are distinct names without spaces", "SyntaxError")
    }
    this.url = address
    this.onopen = this.onmessage = this.onerror = this.onclose = null
    this.binaryType = "arraybuffer"
    this.extensions = this.protocol = ""
    this.readyState = CONNECTING
    const id = ask("WebSocket", "open", address, names.join(), run)
    const hear = (kind, data, code) => tell(this, kind, data, code)
    numbers.set(this, id)
    if (id) {
      sockets.set(id, hear)
      return
    }
    const callback = () => {
      try {
        const url = new URL(address)
        hear("error", url.port === "0"
          ? "The WebSocket port must be between 1 and 65535"
          : `Add \`net.websocket ${url.origin}\` to the grants of app.ts to open this WebSocket`)
      } finally {
        hear("close", "", 1006)
      }
    }
    waiting.set(ask("WebSocket", "fail"), { callback, args: [] })
  }

  get bufferedAmount() {
    const id = numbers.get(this)
    return id ? ask("WebSocket", "buffered", id) : 0
  }

  send(data) {
    if (this.readyState === CONNECTING) throw new DOMException("The WebSocket is still connecting", "InvalidStateError")
    if (this.readyState !== OPEN) return
    const bytes = data instanceof ArrayBuffer || ArrayBuffer.isView(data)
    ask("WebSocket", "send", numbers.get(this), bytes ? data : String(data))
  }

  close(code = 1000, reason = "") {
    code = Number(code)
    if (code !== 1000 && !(code >= 3000 && code <= 4999)) {
      throw new DOMException("A WebSocket closes with 1000 or a code from 3000 to 4999", "InvalidAccessError")
    }
    if (new TextEncoder().encode(reason).length > 123) {
      throw new DOMException("The reason to close a WebSocket takes at most 123 bytes", "SyntaxError")
    }
    if (this.readyState >= CLOSING) return
    this.readyState = CLOSING
    const id = numbers.get(this)
    if (id) ask("WebSocket", "close", id, code, String(reason))
  }
}

function tell(socket, kind, data, code) {
  if ((kind === "open" || kind === "message") && socket.readyState >= CLOSING) return
  const event = new Event(kind)
  if (kind === "open") {
    socket.readyState = OPEN
    socket.protocol = data
  } else if (kind === "message") {
    Object.assign(event, { data, origin: new URL(socket.url).origin, lastEventId: "" })
  } else if (kind === "error") {
    event.message = data
  } else {
    socket.readyState = CLOSED
    sockets.delete(numbers.get(socket))
    Object.assign(event, { code, reason: data, wasClean: code !== 1006 })
  }
  try {
    if (kind === "open") socket.onopen?.(event)
    else if (kind === "message") socket.onmessage?.(event)
    else if (kind === "error") socket.onerror?.(event)
    else socket.onclose?.(event)
  } finally {
    socket.dispatchEvent(event)
  }
}

function addressOf(url) {
  const address = new URL(url)
  if (address.protocol === "https:") address.protocol = "wss:"
  if (address.protocol === "http:") address.protocol = "ws:"
  if (!/^wss?:$/.test(address.protocol) || address.hash) {
    throw new DOMException("A WebSocket address is a ws: or wss: URL without a fragment", "SyntaxError")
  }
  return address.href
}

export {
  startTimeout as setTimeout, startInterval as setInterval, stop as clearTimeout, stop as clearInterval,
  Socket as WebSocket,
}
