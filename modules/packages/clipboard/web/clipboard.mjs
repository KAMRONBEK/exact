// Session-scoped Web adapter for `@exact/clipboard`
// (LLP 1172.008 E2/E3/E7/E12, LLP 1172.008.000 §3.7, LLP 1209.003 D1).
//
// The HTML and PNG sanitizers follow the Rust sanitizer rule for rule
// (`src/sanitize.rs`); both answer `vectors/sanitize.json`. Every call needs an
// explicit call context `{ grants, userActivation, foreground }`, each absent value
// refusing, before `navigator.clipboard` is read. The allowlists are this module's
// own: none is exported, so no caller can widen another session's policy.

export const PACKAGE_ID = "@exact/clipboard";
export const SLICE_NAME = "core";
export const MAX_CLIPBOARD_BYTES = 64 * 1024 * 1024;
export const MAX_DEPTH = 256;

const PNG_SIGNATURE = new Uint8Array([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
const ALLOWED_PNG_CHUNKS = new Set([
  "IHDR", "PLTE", "IDAT", "IEND", "tRNS", "acTL", "fcTL", "fdAT", "sRGB", "gAMA", "pHYs", "cHRM",
]);

function makeError(code, message) {
  const err = new Error(message);
  err.code = code;
  return err;
}

const isAlpha = (c) => (c >= 65 && c <= 90) || (c >= 97 && c <= 122);
/*markup{*/const ALLOWED_TAGS = new Set([
  "a", "b", "blockquote", "br", "code", "div", "em", "h1", "h2", "h3", "h4", "h5", "h6", "hr",
  "i", "li", "ol", "p", "pre", "rp", "rt", "ruby", "span", "strong", "table", "tbody", "td", "th",
  "thead", "tr", "u", "ul",
]);
const DROP_BODY_TAGS = new Set([
  "script", "style", "iframe", "object", "svg", "math", "template", "noscript", "textarea",
  "title", "xmp", "noembed", "noframes",
]);
const VOID_TAGS = new Set(["br", "hr"]);
const BLOCK_TAGS = new Set([
  "p", "div", "h1", "h2", "h3", "h4", "h5", "h6", "li", "tr", "blockquote", "pre", "ul", "ol", "table",
]);
const ALLOWED_SCHEMES = ["http://", "https://", "mailto:"];
const NAMED_ENTITIES = [["amp;", "&"], ["lt;", "<"], ["gt;", ">"], ["quot;", '"'], ["apos;", "'"]];
const ESCAPES = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;", "\0": "�" };
const EOF = Symbol("eof");
const isSpace = (c) => c === 9 || c === 10 || c === 12 || c === 13 || c === 32;
const asciiLower = (s) => s.replace(/[A-Z]/g, (ch) => String.fromCharCode(ch.charCodeAt(0) + 32));
const escapeText = (text) => text.replace(/[&<>"'\0]/g, (ch) => ESCAPES[ch]);

function digitValue(c, radix) {
  if (c >= 48 && c <= 57) return c - 48;
  if (radix === 16 && c >= 97 && c <= 102) return c - 87;
  if (radix === 16 && c >= 65 && c <= 70) return c - 55;
  return -1;
}

function entityAt(s, p) {
  for (const [name, ch] of NAMED_ENTITIES) {
    if (s.startsWith(name, p)) return [ch, name.length];
  }
  if (s.charCodeAt(p) !== 35) return null;
  const x = s.charCodeAt(p + 1);
  const hex = x === 120 || x === 88;
  const start = hex ? 2 : 1;
  const radix = hex ? 16 : 10;
  let digits = 0;
  let value = 0;
  for (;;) {
    const d = digitValue(s.charCodeAt(p + start + digits), radix);
    if (d < 0) break;
    value = Math.min(value * radix + d, 0x110000);
    digits += 1;
  }
  if (digits === 0) return null;
  let used = start + digits;
  if (s.charCodeAt(p + used) === 59) used += 1;
  const bad = value === 0 || value > 0x10ffff || (value >= 0xd800 && value <= 0xdfff);
  return [String.fromCodePoint(bad ? 0xfffd : value), used];
}

/** Decodes numeric references (`;` optional) and the five XML entities; any other `&` stays. */
function decodeEntities(raw) {
  let out = "";
  let run = 0;
  let i = 0;
  while (i < raw.length) {
    if (raw.charCodeAt(i) !== 38) {
      i += 1;
      continue;
    }
    const hit = entityAt(raw, i + 1);
    if (!hit) {
      i += 1;
      continue;
    }
    out += raw.slice(run, i) + hit[0];
    i += 1 + hit[1];
    run = i;
  }
  return out + raw.slice(run);
}

function safeHref(raw) {
  const decoded = decodeEntities(raw).replace(/[\u0000-\u001f\u007f]/g, "");
  let a = 0;
  let b = decoded.length;
  while (a < b && decoded.charCodeAt(a) === 32) a += 1;
  while (b > a && decoded.charCodeAt(b - 1) === 32) b -= 1;
  const value = decoded.slice(a, b);
  const lower = asciiLower(value);
  return ALLOWED_SCHEMES.some((scheme) => lower.startsWith(scheme)) ? value : null;
}

function parseTag(s, i) {
  let p = i + 1;
  const end = s.charCodeAt(p) === 47;
  if (end) p += 1;
  if (!isAlpha(s.charCodeAt(p))) return null;
  const nameStart = p;
  while (p < s.length && !isSpace(s.charCodeAt(p)) && s.charCodeAt(p) !== 47 && s.charCodeAt(p) !== 62) p += 1;
  const name = asciiLower(s.slice(nameStart, p));
  let href = null;
  for (;;) {
    while (p < s.length && (isSpace(s.charCodeAt(p)) || s.charCodeAt(p) === 47)) p += 1;
    if (p >= s.length) return EOF;
    if (s.charCodeAt(p) === 62) return { tag: { name, end, href }, after: p + 1 };
    const attrStart = p;
    p += 1;
    while (p < s.length) {
      const c = s.charCodeAt(p);
      if (isSpace(c) || c === 47 || c === 62 || c === 61) break;
      p += 1;
    }
    const attr = s.slice(attrStart, p);
    while (p < s.length && isSpace(s.charCodeAt(p))) p += 1;
    let value = "";
    if (s.charCodeAt(p) === 61) {
      p += 1;
      while (p < s.length && isSpace(s.charCodeAt(p))) p += 1;
      const q = s.charCodeAt(p);
      if (q === 34 || q === 39) {
        const close = s.indexOf(s[p], p + 1);
        if (close < 0) return EOF;
        value = s.slice(p + 1, close);
        p = close + 1;
      } else {
        const start = p;
        while (p < s.length && !isSpace(s.charCodeAt(p)) && s.charCodeAt(p) !== 62) p += 1;
        value = s.slice(start, p);
      }
    }
    if (href === null && asciiLower(attr) === "href") href = value;
  }
}

function skipBody(s, from, name) {
  let p = from;
  for (;;) {
    const off = s.indexOf("</", p);
    if (off < 0) return null;
    const at = off + 2;
    const after = at + name.length;
    if (s.length >= after && asciiLower(s.slice(at, after)) === name) {
      const c = s.charCodeAt(after);
      if (after >= s.length || isSpace(c) || c === 47 || c === 62) {
        const close = s.indexOf(">", after);
        return close < 0 ? null : close + 1;
      }
    }
    p = at;
  }
}

function emitTag(s, tag, after, open) {
  if (!tag.end && DROP_BODY_TAGS.has(tag.name)) return { html: "", next: skipBody(s, after, tag.name) };
  if (!ALLOWED_TAGS.has(tag.name)) return { html: "", next: after };
  const name = tag.name;
  const isVoid = VOID_TAGS.has(name);
  if (tag.end) {
    let html = "";
    const at = open.lastIndexOf(name);
    if (at >= 0) {
      const closed = open.splice(at);
      for (let k = closed.length - 1; k >= 0; k -= 1) html += `</${closed[k]}>`;
    }
    return { html, next: after };
  }
  if (!isVoid && open.length >= MAX_DEPTH) return { html: "", next: after };
  let html = `<${name}`;
  const href = name === "a" && tag.href !== null ? safeHref(tag.href) : null;
  if (href !== null) html += ` href="${escapeText(href)}"`;
  html += ">";
  if (!isVoid) open.push(name);
  return { html, next: after };
}

/** Rebuilds clipboard HTML from the allowlist (`src/sanitize.rs` states the rules). */
export function sanitizeHtml(raw, maxBytes = MAX_CLIPBOARD_BYTES) {
  const s = String(raw);
  const bytes = new TextEncoder().encode(s).byteLength;
  if (bytes > maxBytes) {
    throw makeError("PAYLOAD_TOO_LARGE", `clipboard HTML exceeds ${maxBytes} byte cap`);
  }
  let out = "";
  const open = [];
  let i = 0;
  let textStart = 0;
  while (i < s.length) {
    if (s.charCodeAt(i) !== 60) {
      i += 1;
      continue;
    }
    out += escapeText(decodeEntities(s.slice(textStart, i)));
    const c1 = s.charCodeAt(i + 1);
    let next;
    if (c1 === 33 && s.startsWith("<!--", i)) {
      const e = s.indexOf("-->", i + 4);
      next = e < 0 ? null : e + 3;
    } else if (c1 === 33 || c1 === 63) {
      const e = s.indexOf(">", i);
      next = e < 0 ? null : e + 1;
    } else {
      const parsed = parseTag(s, i);
      if (parsed === EOF) {
        next = null;
      } else if (parsed === null) {
        out += "&lt;";
        next = i + 1;
      } else {
        const emitted = emitTag(s, parsed.tag, parsed.after, open);
        out += emitted.html;
        next = emitted.next;
      }
    }
    if (next === null) {
      textStart = s.length;
      break;
    }
    i = next;
    textStart = next;
  }
  out += escapeText(decodeEntities(s.slice(textStart)));
  while (open.length) out += `</${open.pop()}>`;
  return out;
}

// Sanitized tags are balanced, and literal angle brackets occur only in tags.
function plainText(clean) {
  let text = "";
  let atLineStart = true;
  let separator = "";
  let annotationDepth = 0;
  for (const [run, tag] of clean.matchAll(/<\/?([a-z0-9]+)[^>]*>|[^<]+/g)) {
    if (tag === "rt" || tag === "rp") {
      annotationDepth += run[1] === "/" ? -1 : 1;
      continue;
    }
    if (annotationDepth) continue;
    if (tag && !VOID_TAGS.has(tag)) {
      if (BLOCK_TAGS.has(tag) && !atLineStart) separator = "\n";
      continue;
    }
    const value = tag ? "\n" : decodeEntities(run);
    text += separator + value;
    atLineStart = value.endsWith("\n");
    separator = "";
  }
  return text;
}

/*}else{*//*}markup*//*link{*/
/** The formatted form of an address, or null (`src/link.rs` states the rule). */
export function linkHtml(url, title, maxBytes = MAX_CLIPBOARD_BYTES) {
  if (!/^[a-z][a-z0-9+.-]*:[^\0-\x20\x7f]+$/i.test(url)) {
    throw makeError("INVALID_URL", "writeUrl takes an absolute address without spaces");
  }
  checkText(url, maxBytes);
  if (!title) return null;
  const html = sanitizeHtml(`<a href="${escapeText(url)}">${escapeText(title)}</a>`, maxBytes);
  return html.startsWith("<a href=") ? html : null;
}
/*}else{*//*}link*/
function checkText(text, maxBytes) {
  if (new TextEncoder().encode(text).byteLength > maxBytes) {
    throw makeError("PAYLOAD_TOO_LARGE", `clipboard text exceeds ${maxBytes} byte cap`);
  }
}

const CRC32 = Uint32Array.from({ length: 256 }, (_, c) => {
  for (let bit = 0; bit < 8; bit++) c = (c >>> 1) ^ (c & 1 ? 0xedb88320 : 0);
  return c;
});

export function crc32Ieee(bytes) {
  const advance = c => (c >>> 8) ^ CRC32[c & 255];
  let crc = 0xffffffff;
  for (let i = 0; i < bytes.length; i++) crc = advance(crc ^ bytes[i]);
  return (~crc) >>> 0;
}

/** Keeps `ALLOWED_PNG_CHUNKS` in order after the checks `src/sanitize.rs` states. */
export function sanitizePng(rawBytes, maxBytes = MAX_CLIPBOARD_BYTES) {
  const bytes = rawBytes instanceof Uint8Array ? rawBytes : new Uint8Array(rawBytes);
  if (bytes.byteLength > maxBytes) {
    throw makeError("PAYLOAD_TOO_LARGE", `PNG payload exceeds ${maxBytes} byte cap`);
  }
  if (bytes.byteLength < 8 || PNG_SIGNATURE.some((b, i) => bytes[i] !== b)) {
    throw makeError("INVALID_PNG_SIGNATURE", "invalid PNG signature");
  }
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const kept = [PNG_SIGNATURE];
  let pos = 8;
  while (pos < bytes.byteLength) {
    if (bytes.byteLength - pos < 12) throw makeError("TRUNCATED_CHUNK", "truncated PNG chunk");
    const len = view.getUint32(pos, false);
    if (len > bytes.byteLength - pos - 12) throw makeError("TRUNCATED_CHUNK", "truncated PNG chunk");
    const typeBytes = bytes.subarray(pos + 4, pos + 8);
    const kind = String.fromCharCode(...typeBytes);
    if (!typeBytes.every(isAlpha)) throw makeError("INVALID_CHUNK_TYPE", `invalid PNG chunk type ${kind}`);
    const dataEnd = pos + 8 + len;
    if (crc32Ieee(bytes.subarray(pos + 4, dataEnd)) !== view.getUint32(dataEnd, false)) {
      throw makeError("BAD_CHUNK_CRC", `PNG chunk ${kind} CRC mismatch`);
    }
    if (pos === 8 && kind !== "IHDR") throw makeError("MISSING_IHDR", "PNG must begin with IHDR");
    if (ALLOWED_PNG_CHUNKS.has(kind)) {
      kept.push(bytes.subarray(pos, dataEnd + 4));
    } else if (isAlpha(typeBytes[0]) && typeBytes[0] <= 90) {
      throw makeError("UNKNOWN_CRITICAL_CHUNK", `PNG critical chunk ${kind} is not allowed`);
    }
    pos = dataEnd + 4;
    if (kind === "IEND") {
      const out = new Uint8Array(kept.reduce((n, part) => n + part.byteLength, 0));
      let cursor = 0;
      for (const part of kept) {
        out.set(part, cursor);
        cursor += part.byteLength;
      }
      return out;
    }
  }
  throw pos === 8
    ? makeError("MISSING_IHDR", "PNG must begin with IHDR")
    : makeError("MISSING_IEND", "PNG stream missing IEND");
}

/*picture{*/
/** The most pixels of a picture that the app copies or pastes. */
const MAX_PIXELS = 64_000_000;

function checkPixels(width, height) {
  if (width * height > MAX_PIXELS) throw makeError("PAYLOAD_TOO_LARGE", "the picture has more than 64 million pixels");
}

/** The data of each chunk of one type in a PNG. */
function chunksOf(png, type) {
  const view = new DataView(png.buffer);
  const found = [];
  for (let at = 8; at + 8 <= png.length; at += view.getUint32(at) + 12) {
    if (view.getUint32(at + 4) === type) found.push(png.subarray(at + 8, at + 8 + view.getUint32(at)));
  }
  return found;
}

/** The sanitized PNG of a picture, upright as the page shows it. */
async function pngOf(blob, env, maxBytes) {
  const bytes = new Uint8Array(await blob.arrayBuffer());
  const isPng = bytes.length >= 24 && PNG_SIGNATURE.every((b, i) => bytes[i] === b);
  if (isPng) {
    // The header comes first, with the width and the height.
    const header = new DataView(bytes.buffer);
    checkPixels(header.getUint32(16), header.getUint32(20));
  }
  let bitmap, png = bytes;
  try {
    bitmap = await env.createImageBitmap(blob);
  } catch {
    throw makeError("INVALID_IMAGE", "the browser cannot decode the picture");
  }
  try {
    checkPixels(bitmap.width, bitmap.height);
    // A canvas can change the pixels, so a PNG without EXIF, which can turn it, keeps its own.
    if (isPng && !chunksOf(bytes, 0x65584966).length) {
      // Firefox and Safari draw a damaged PNG as far as it goes. Another app may refuse the copy.
      const data = new Blob(chunksOf(bytes, 0x49444154)).stream();
      await data.pipeThrough(new DecompressionStream("deflate")).pipeTo(new WritableStream()).catch(() => {
        throw makeError("INVALID_IMAGE", "the pixels of the picture are damaged");
      });
    } else {
      const canvas = env.document.createElement("canvas");
      canvas.width = bitmap.width;
      canvas.height = bitmap.height;
      const context = canvas.getContext("2d");
      context?.drawImage(bitmap, 0, 0);
      // A canvas above the browser's own limit has no context or gives no PNG.
      const drawn = context && await new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
      if (!drawn) throw makeError("PAYLOAD_TOO_LARGE", "the browser has no canvas for a picture of this size");
      png = new Uint8Array(await drawn.arrayBuffer());
    }
  } finally {
    bitmap.close();
  }
  try {
    return sanitizePng(png, maxBytes);
  } catch (err) {
    throw err.code === "PAYLOAD_TOO_LARGE" ? err : makeError("INVALID_IMAGE", err.code);
  }
}
/*}else{*//*}picture*//*image{*/
/** The file at `address`. The read stops at the limit, so a larger file does not fill the memory. */
async function load(address, env, maxBytes, BlobCtor) {
  const parts = [];
  let size = 0;
  try {
    const response = await env.fetch(address);
    if (!response.ok) throw response.status;
    const reader = response.body.getReader();
    for (;;) {
      const { done, value } = await reader.read();
      if (done) return new BlobCtor(parts, { type: response.headers.get("content-type") ?? "" });
      size += value.byteLength;
      if (size > maxBytes) {
        reader.cancel().catch(() => {});
        break;
      }
      parts.push(value);
    }
  } catch {
    throw makeError("UNREADABLE_SOURCE", "the page cannot read the picture. Another origin has to allow it with CORS");
  }
  throw makeError("PAYLOAD_TOO_LARGE", `the picture exceeds ${maxBytes} byte cap`);
}

/** The sanitized PNG of the picture that `source` names. */
async function pictureAt(source, env, maxBytes, BlobCtor) {
  // A published picture has another address. `image src` takes the same spellings.
  const [, name, rest] = /^\/?(?:\.\/)*([^?#]*)(.*)$/s.exec(source);
  const address = Object.hasOwn(env.images ?? {}, name) ? env.images[name] + rest : source;
  return pngOf(await load(address, env, maxBytes, BlobCtor), env, maxBytes);
}
/*}else{*//*}image*//*paste{*/
/** The sanitized PNG of the first picture in `items`, or null without one (`swift/ReadImage.swift` states the rule). */
async function firstPicture(items, env, maxBytes) {
  let failure = null;
  for (const item of items) {
    const types = item.types.filter((type) => type.startsWith("image/") && type !== "image/svg+xml");
    types.sort((a, b) => (b === "image/png") - (a === "image/png"));
    for (const type of types) {
      try {
        const blob = await item.getType(type);
        if (blob.size > maxBytes) throw makeError("PAYLOAD_TOO_LARGE", `the picture exceeds ${maxBytes} byte cap`);
        return await pngOf(blob, env, maxBytes);
      } catch (err) {
        // A picture that the browser cannot give or decode leaves the next one to try.
        if (err.name === "NotAllowedError" || err.code === "PAYLOAD_TOO_LARGE") throw err;
        failure ??= err;
      }
    }
  }
  if (failure) throw failure;
  return null;
}
/*}else{*//*}paste*//** Grant names from grant lines (the first word of each) or from an iterable of names. */
function grantNames(grants) {
  if (typeof grants === "string") {
    return new Set(grants.split("\n").map((line) => line.trim().split(/\s+/)[0]).filter(Boolean));
  }
  return new Set(grants && typeof grants[Symbol.iterator] === "function" ? grants : []);
}

/**
 * A session over `env.clipboard` (or `env.navigator.clipboard`), read only once a call
 * is admitted. Each call takes the door's call context `{ grants, userActivation,
 * foreground }`; a missing value refuses, checked in the door's order: grant, user
 * activation, foreground.
 */
export function createClipboardSession(env = globalThis) {
  const clipboardNow = () => env?.clipboard ?? env?.navigator?.clipboard ?? null;
  const ClipboardItemCtor = env?.ClipboardItem ?? null;
  const BlobCtor = env?.Blob ?? globalThis.Blob;
  const maxBytes = typeof env?.maxBytes === "number" ? env.maxBytes : MAX_CLIPBOARD_BYTES;
  let destroyed = false;
  let pending;
  /*paste{*/const pasted = new Set();
  /*}else{*//*}paste*/
  // Start an idle write inside the press. Later writes wait to prepare their
  // data until the browser has accepted or refused the previous item.
  function ordered(write) {
    return (...args) => {
      const run = () => write(...args);
      const result = pending ? pending.then(run) : run();
      const release = () => {
        if (pending === done) pending = undefined;
      };
      const done = result.then(release, release);
      pending = done;
      return result;
    };
  }

  /** Refuses, or answers the clipboard to use: it is read only after admission. */
  function admit(operation, context, grant, needsActivation) {
    if (destroyed) throw makeError("SESSION_DESTROYED", `${PACKAGE_ID} session is destroyed`);
    const call = context ?? {};
    if (!grantNames(call.grants).has(grant)) {
      throw makeError("GRANT_DENIED", `${operation} needs the ${grant} grant`);
    }
    if (needsActivation && call.userActivation !== true) {
      throw makeError("USER_ACTIVATION_REQUIRED", `${operation} requires user activation`);
    }
    if (call.foreground !== true) {
      throw makeError("FOREGROUND_REQUIRED", `${operation} requires foreground state`);
    }
    return clipboardNow();
  }

  async function writeItem(clipboard, operation, parts) {
    if (typeof clipboard?.write !== "function" || typeof ClipboardItemCtor !== "function") {
      throw makeError("UNAVAILABLE", `navigator.clipboard.write is unavailable for ${operation}`);
    }
    // The Promise<Blob> goes into the item synchronously, inside the activation (LLP 1172.008.000 §3.7).
    const entries = {};
    for (const [type, data] of Object.entries(parts)) {
      entries[type] = Promise.resolve(new BlobCtor([data], { type }));
    }
    await clipboard.write([new ClipboardItemCtor(entries)]);
  }

  return {
    packageId: PACKAGE_ID,
    sliceName: SLICE_NAME,

    async readText(context) {
      const clipboard = admit("readText", context, "clipboard.read", true);
      if (typeof clipboard?.readText !== "function") {
        throw makeError("UNAVAILABLE", "navigator.clipboard.readText is unavailable");
      }
      const value = await clipboard.readText();
      // A browser answers "" when the clipboard holds no text.
      if (typeof value !== "string" || value === "") return { text: null };
      checkText(value, maxBytes);
      return { text: value };
    },

/*paste{*/    async readImage(context, signal) {
      const clipboard = admit("readImage", context, "clipboard.read", true);
      if (typeof clipboard?.read !== "function") {
        throw makeError("UNAVAILABLE", "navigator.clipboard.read is unavailable");
      }
      // Safari allows a read only inside the press, so nothing waits before it.
      const png = await firstPicture(await clipboard.read(), env, maxBytes);
      if (!png) return { path: null, type: null, width: null, height: null };
      signal?.throwIfAborted();
      if (destroyed) throw makeError("SESSION_DESTROYED", `${PACKAGE_ID} session is destroyed`);
      const type = "image/png";
      const path = env.URL.createObjectURL(new BlobCtor([png], { type }));
      pasted.add(path);
      const header = new DataView(png.buffer);
      return { path, type, width: header.getUint32(16), height: header.getUint32(20) };
    },

/*}else{*//*}paste*/    writeText: ordered(async (text, context) => {
      const clipboard = admit("writeText", context, "clipboard.write", false);
      const value = String(text);
      checkText(value, maxBytes);
      if (typeof clipboard?.writeText !== "function") {
        throw makeError("UNAVAILABLE", "navigator.clipboard.writeText is unavailable");
      }
      await clipboard.writeText(value);
    }),

    /*html{*/writeHtml: ordered(async (rawHtml, context, text) => {
      const clipboard = admit("writeHtml", context, "clipboard.write", false);
      const clean = sanitizeHtml(String(rawHtml), maxBytes);
      const plain = text ?? plainText(clean);
      checkText(plain, maxBytes);
      await writeItem(clipboard, "writeHtml", { "text/html": clean, "text/plain": plain });
      return clean;
    }),
    /*}else{*//*}html*//*link{*/
    writeUrl: ordered(async (url, title, context) => {
      const clipboard = admit("writeUrl", context, "clipboard.write", false);
      const html = linkHtml(String(url), title, maxBytes);
      const parts = { "text/plain": String(url) };
      if (html) parts["text/html"] = html;
      await writeItem(clipboard, "writeUrl", parts);
    }),
    /*}else{*//*}link*/

    writePng: ordered(async (png, context) => {
      const clipboard = admit("writePng", context, "clipboard.write", false);
      if (!(png instanceof Uint8Array || png instanceof ArrayBuffer || Array.isArray(png))) {
        throw makeError("INVALID_ARGUMENT", "writePng takes PNG bytes");
      }
      let clean;
      try {
        clean = sanitizePng(png, maxBytes);
      } catch (err) {
        if (err.code === "PAYLOAD_TOO_LARGE") throw err;
        throw makeError("INVALID_PNG", err.code);
      }
      await writeItem(clipboard, "writePng", { "image/png": clean });
    }),

/*image{*/    writeImage: ordered(async (source, context) => {
      const clipboard = admit("writeImage", context, "clipboard.write", false);
      if (typeof clipboard?.write !== "function" || typeof ClipboardItemCtor !== "function") {
        throw makeError("UNAVAILABLE", "navigator.clipboard.write is unavailable for writeImage");
      }
      // Safari takes a write only inside the press, so the item holds the promise of its picture.
      const png = pictureAt(String(source), env, maxBytes, BlobCtor).then((clean) => new BlobCtor([clean], { type: "image/png" }));
      let reason;
      png.catch((err) => { reason = err; });
      try {
        await clipboard.write([new ClipboardItemCtor({ "image/png": png })]);
      } catch (err) {
        // The browser reports only that the item had no data.
        throw reason ?? err;
      }
    }),

/*}else{*//*}image*/    destroy() {
      destroyed = true;/*paste{*/
      for (const path of pasted) env.URL.revokeObjectURL(path);
      pasted.clear();/*}else{*//*}paste*/
    },

    isDestroyed() {
      return destroyed;
    },
  };
}

/**
 * A refusal's string code: the host takes no other. A browser's `DOMException` has a numeric
 * legacy `code`, which is 0 for a permission the person denied.
 */
function refusalCode(err, denied) {
  if (err?.name === "NotAllowedError" || err?.code === "PERMISSION_DENIED") return denied;
  return typeof err?.code === "string" ? err.code : "UNAVAILABLE";
}

/**
 * The runtime's entry (`host/web-js/modules.js` calls `implementation(context)`): a session
 * over the page's clipboard whose call context is the app's grant lines, the page's
 * foreground and the browser's transient user activation. `host` is the page's globals;
 * `host.navigator.clipboard` is read only by an admitted call.
 */
export function implementation(context, host = globalThis) {
  const session = createClipboardSession({
    get clipboard() {
      return host.navigator?.clipboard ?? null;
    },
    ClipboardItem: host.ClipboardItem ?? null,
    Blob: host.Blob ?? globalThis.Blob,/*image{*/
    images: context?.config?.images,
    fetch: (address) => host.fetch(address),/*}else{*//*}image*//*picture{*/
    document: host.document,
    createImageBitmap: (blob) => host.createImageBitmap(blob),/*}else{*//*}picture*//*paste{*/
    URL: host.URL,/*}else{*//*}paste*/
  });
  const callContext = () => ({
    grants: context?.grants ?? "",
    get foreground() { return context?.foreground?.() === true; },
    userActivation: host.navigator?.userActivation?.isActive === true,
  });
  const answer = (run, denied = "PERMISSION_DENIED") => run().then(
    (value) => value ?? null,
    (err) => ({ error: refusalCode(err, denied) }),
  );
  // The Clipboard API cannot restrict synchronization or expire a copy.
  const copy = (args, run) => args?.localOnly || args?.expiresIn != null
    ? Promise.resolve({ error: "UNAVAILABLE" })
    : answer(run);
  return {
    readText: () => answer(() => session.readText(callContext()), "PermissionDenied"),
/*paste{*/    readImage: (_, signal) => answer(() => session.readImage(callContext(), signal), "PermissionDenied"),
/*}else{*//*}paste*/    writeText: (args) => copy(args, () => session.writeText(args?.text, callContext())),
    /*html{*/writeHtml: (args) => copy(args, () => session.writeHtml(args?.html, callContext(), args?.text)),
    /*}else{*//*}html*//*link{*/writeUrl: (args) => answer(() => session.writeUrl(args?.url, args?.title, callContext())),
    /*}else{*//*}link*//*image{*/    writeImage: (args) => answer(() => session.writeImage(args?.source, callContext())),
/*}else{*//*}image*/    writePng: (args) => answer(() => session.writePng(args?.png, callContext())),
    destroy: () => session.destroy(),
  };
}
