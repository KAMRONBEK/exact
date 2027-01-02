import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { modules } from "../../../../web/src/modules.js";
import * as clipboardModule from "./clipboard.mjs";

const { createClipboardSession, crc32Ieee, implementation, sanitizeHtml, sanitizePng } = clipboardModule;
const SOURCE_PATH = new URL("./clipboard.mjs", import.meta.url);
const VECTORS = JSON.parse(readFileSync(new URL("../vectors/sanitize.json", import.meta.url), "utf8"));
const METADATA_VECTOR = VECTORS.png.find((v) => v.name === "keeps image and APNG chunks, strips metadata");
const [BADGE, TURNED] = ["badge", "turned"].map((name) => readFileSync(new URL(`../tests/image/assets/${name}.png`, import.meta.url)));
const SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
const GRANTED = { grants: "clipboard.read\nclipboard.write", userActivation: true, foreground: true };

// A Blob's media type without the parameters some runtimes append (`;charset=utf-8`).
const mediaType = (blob) => blob.type.split(";")[0];
const hex = (text) => Uint8Array.from(text.match(/../g) ?? [], (h) => parseInt(h, 16));

function concat(parts) {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.byteLength, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.byteLength;
  }
  return out;
}

/** A vector's chunk bytes, built with this side's CRC. */
function vectorChunk([kind, dataHex, flag]) {
  const data = hex(dataHex);
  const chunk = new Uint8Array(12 + data.byteLength);
  const view = new DataView(chunk.buffer);
  view.setUint32(0, data.byteLength, false);
  chunk.set(new TextEncoder().encode(kind), 4);
  chunk.set(data, 8);
  const crc = crc32Ieee(chunk.subarray(4, 8 + data.byteLength));
  view.setUint32(8 + data.byteLength, flag === "bad-crc" ? (crc ^ 1) >>> 0 : crc, false);
  return chunk;
}

function vectorPng(v) {
  const bytes = concat([
    v.signature ? hex(v.signature) : Uint8Array.from(SIGNATURE),
    ...v.chunks.map(vectorChunk),
    hex(v.trailing ?? ""),
  ]);
  return bytes.subarray(0, bytes.byteLength - (v.truncate ?? 0));
}

function vectorExpected(v) {
  if (v.error) return { error: v.error };
  return { bytes: concat([Uint8Array.from(SIGNATURE), ...v.kept.map((i) => vectorChunk(v.chunks[i]))]) };
}

/** Every vector `mod`'s sanitizers disagree with, by name. */
function vectorMismatches(vectors, mod) {
  const mismatches = [];
  for (const v of vectors.html) {
    const got = mod.sanitizeHtml(v.input);
    if (got !== v.output) mismatches.push(`html ${v.name}: got ${JSON.stringify(got)}`);
  }
  for (const v of vectors.png) {
    let got;
    try {
      got = { bytes: mod.sanitizePng(vectorPng(v)) };
    } catch (err) {
      got = { error: err.code };
    }
    const want = vectorExpected(v);
    const same = want.error ? got.error === want.error : got.bytes && Buffer.from(got.bytes).equals(Buffer.from(want.bytes));
    if (!same) mismatches.push(`png ${v.name}: got ${got.error ?? got.bytes.byteLength}`);
  }
  return mismatches;
}

/** A fake async clipboard recording every touch, and a recording `ClipboardItem`. */
function makeClipboard() {
  const touches = [];
  let text = null;
  const items = [];
  const clipboard = {
    async readText() {
      touches.push("readText");
      return text;
    },
    async writeText(value) {
      touches.push("writeText");
      text = value;
    },
    async write(list) {
      touches.push("write");
      items.push(...list);
    },
    async writeHtml() {
      touches.push("writeHtml");
    },
  };
  class ClipboardItem {
    constructor(entries) {
      this.entries = entries;
      this.promisedAtConstruction = Object.values(entries).every((v) => v instanceof Promise);
    }
  }
  /** What the last written item holds for this type. */
  const last = async (type) => (await items.at(-1).entries[type]).text();
  return { clipboard, ClipboardItem, touches, items, last };
}

/** The text of each part of the one item that a session wrote. */
async function written({ items: [item, ...more] }) {
  expect(more).toEqual([]);
  const parts = Object.entries(item.entries).map(async ([type, blob]) => [type, await (await blob).text()]);
  return Object.fromEntries(await Promise.all(parts));
}

/** Imports the module with each `[anchor, replacement]` applied, each anchor matching exactly once. */
async function mutated(name, edits) {
  let source = readFileSync(SOURCE_PATH, "utf8");
  for (const [anchor, replacement] of edits) {
    expect(source.split(anchor).length - 1).toBe(1);
    source = source.replace(anchor, replacement);
  }
  const tag = `\n// seed: ${name}\n`;
  const url = URL.createObjectURL(new Blob([source, tag], { type: "text/javascript" }));
  try {
    return await import(url);
  } finally {
    URL.revokeObjectURL(url);
  }
}

/** An app's clipboard whose pictures all answer `body`, in a browser that draws a `bitmap`. */
function pictures({ mod = clipboardModule, body = vectorPng(METADATA_VECTOR), status = 200, fails = false, bitmap = { width: 2, height: 1 }, canvas = {}, loading, grants = "clipboard.write", maxBytes } = {}) {
  const fake = makeClipboard();
  const seen = { fake, fetched: [], asked: 0, drawn: 0, opened: 0, closed: 0 };
  const write = fake.clipboard.write;
  // A browser rejects the write when the data of its item fails, and names no reason.
  fake.clipboard.write = async (list) => {
    seen.asked += 1;
    try {
      await Promise.all(list.flatMap((item) => Object.values(item.entries)));
    } catch {
      throw new DOMException("no data", "DataError");
    }
    await write(list);
  };
  const host = {
    ...fake,
    images: { "assets/badge.png": "/a/badge.1234.png" },
    async fetch(address) {
      seen.fetched.push(address);
      await loading;
      if (fails) throw new TypeError("blocked");
      return new Response(body, { status });
    },
    async createImageBitmap() {
      if (!bitmap) throw new DOMException("no picture", "InvalidStateError");
      seen.opened += 1;
      return { ...bitmap, close: () => { seen.closed += 1; } };
    },
    document: {
      createElement: () => ({
        getContext: () => canvas && { drawImage: () => { seen.drawn += 1; } },
        toBlob: (done) => done(new Blob([vectorPng(METADATA_VECTOR)])),
      }),
    },
  };
  const session = mod.createClipboardSession(maxBytes ? { ...host, maxBytes } : host);
  const context = { grants, userActivation: true, foreground: true };
  seen.copy = (source) => session.writeImage(source, context).then(() => null, (err) => ({ error: err.code }));
  return seen;
}

/** An app whose clipboard holds `items`, each a map from a type to its bytes or to the error of their read, in a browser that draws `bitmap`. */
function pasting(items, { mod = clipboardModule, bitmap = { width: 2, height: 1 }, grants = "clipboard.read", active = true, secure = true, decoding } = {}) {
  const seen = { reads: 0, live: new Map(), drawn: 0 };
  const read = async () => {
    seen.reads += 1;
    if (items instanceof Error) throw items;
    const getType = async (item, type) => {
      if (item[type] instanceof Error) throw item[type];
      return new Blob([item[type]], { type });
    };
    return items.map((item) => ({ types: Object.keys(item), getType: (type) => getType(item, type) }));
  };
  const host = {
    navigator: { clipboard: secure ? { read } : undefined, userActivation: { isActive: active } },
    Blob,
    URL: {
      createObjectURL(blob) {
        const address = `blob:${seen.live.size}`;
        seen.live.set(address, blob);
        return address;
      },
      revokeObjectURL: (address) => seen.live.delete(address),
    },
    async createImageBitmap(blob) {
      await decoding;
      if ((await blob.text()).startsWith("broken")) throw new DOMException("no picture", "InvalidStateError");
      return { ...bitmap, close() {} };
    },
    document: {
      createElement: () => ({
        getContext: () => ({ drawImage: () => { seen.drawn += 1; } }),
        toBlob: (done) => done(new Blob([vectorPng(METADATA_VECTOR)])),
      }),
    },
  };
  seen.app = mod.implementation({ grants, foreground: () => true }, host);
  seen.host = host;
  seen.file = async (address) => Buffer.from(await seen.live.get(address).arrayBuffer());
  return seen;
}

const NO_PICTURE = { path: null, type: null, width: null, height: null };

/** Clipboard touches a session makes when every call omits its call context. */
async function touchesWithoutContext(mod) {
  const fake = makeClipboard();
  const session = mod.createClipboardSession(fake);
  const png = vectorPng(VECTORS.png[0]);
  for (const call of [() => session.readText(), () => session.writeText("t"), () => session.writeHtml("<b>h</b>"), () => session.writePng(png)]) {
    await call().catch(() => {});
  }
  return fake.touches.length;
}

/** Whether `writeHtml` goes through `clipboard.write` with a Promise<Blob> built at construction. */
async function htmlUsesClipboardItem(mod) {
  const fake = makeClipboard();
  const session = mod.createClipboardSession(fake);
  const pending = session.writeHtml('<p onclick="x()"><ruby>日<rt>ひ</rt></ruby><script>evil()</script></p>', GRANTED);
  const [item] = fake.items;
  const clean = await pending;
  if (fake.touches.join() !== "write" || fake.items.length !== 1 || !item?.promisedAtConstruction) return false;
  const html = await item.entries["text/html"];
  const plain = await item.entries["text/plain"];
  if (!html || !plain || Object.keys(item.entries).length !== 2) return false;
  return clean === "<p><ruby>日<rt>ひ</rt></ruby></p>" && mediaType(html) === "text/html" && (await html.text()) === clean
    && mediaType(plain) === "text/plain" && (await plain.text()) === "日";
}

describe("@exact/clipboard web sanitizers", () => {
  test("answer every shared vector exactly as the Rust sanitizer does", () => {
    expect(crc32Ieee(new TextEncoder().encode("123456789"))).toBe(0xcbf43926);
    expect(VECTORS.html.length).toBeGreaterThanOrEqual(30);
    expect(VECTORS.png.length).toBeGreaterThanOrEqual(13);
    expect(vectorMismatches(VECTORS, clipboardModule)).toEqual([]);
  });

  test("seeded: a wrong expectation is refused by the comparison", () => {
    const vectors = structuredClone(VECTORS);
    vectors.html[1].output = vectors.html[1].input;
    vectors.png[0].kept = [0, 1, 2, 3, 4, 5, 6, 7];
    const mismatches = vectorMismatches(vectors, clipboardModule);
    expect(mismatches.length).toBe(2);
    expect(mismatches[0]).toContain("single-quoted javascript href");
    expect(mismatches[1]).toContain("keeps image and APNG chunks");
  });

  test("seeded: a regex blocklist sanitizer fails the shared vectors", async () => {
    const blocklist = await mutated("blocklist", [[
      "export function sanitizeHtml(raw, maxBytes = MAX_CLIPBOARD_BYTES) {",
      "export function sanitizeHtml(raw) { return String(raw).replace(/<script\\b[^>]*>[\\s\\S]*?<\\/script>/gi, '').replace(/\\s+on[a-z]+\\s*=\\s*(\"[^\"]*\"|'[^']*'|[^\\s>]+)/gi, ''); }\nexport function unusedSanitizeHtml(raw, maxBytes = MAX_CLIPBOARD_BYTES) {",
    ]]);
    const mismatches = vectorMismatches(VECTORS, blocklist);
    expect(mismatches.some((m) => m.includes("single-quoted javascript href"))).toBe(true);
    expect(mismatches.some((m) => m.includes("split script tag"))).toBe(true);
  });

  test("refuses HTML and PNG over the cap", () => {
    expect(() => sanitizeHtml("<p>1234567890</p>", 5)).toThrow("exceeds 5 byte cap");
    expect(() => sanitizePng(vectorPng(VECTORS.png[0]), 10)).toThrow("exceeds 10 byte cap");
  });
});

describe("@exact/clipboard web session", () => {
  test("touches nothing without an explicit call context", async () => {
    expect(await touchesWithoutContext(clipboardModule)).toBe(0);
    const fake = makeClipboard();
    const session = createClipboardSession(fake);
    await expect(session.readText()).rejects.toMatchObject({ code: "GRANT_DENIED" });
    await expect(session.readText({ grants: "clipboard.read" })).rejects.toMatchObject({ code: "USER_ACTIVATION_REQUIRED" });
    await expect(session.readText({ grants: ["clipboard.read"], userActivation: true })).rejects.toMatchObject({ code: "FOREGROUND_REQUIRED" });
    await expect(session.writeText("x", { grants: "clipboard.read", foreground: true })).rejects.toMatchObject({ code: "GRANT_DENIED" });
    expect(fake.touches).toEqual([]);
  });

  test("seeded: a context defaulting to granted touches the clipboard and is refused", async () => {
    const seeded = await mutated("default-context", [[
      "const call = context ?? {};",
      'const call = context ?? { grants: "clipboard.read\\nclipboard.write", userActivation: true, foreground: true };',
    ]]);
    expect(await touchesWithoutContext(seeded)).toBe(4);
  });

  test("writes HTML through clipboard.write with a Promise<Blob> ClipboardItem", async () => {
    expect(await htmlUsesClipboardItem(clipboardModule)).toBe(true);
  });

  test("writes prepare and finish in press order, even after a refusal", async () => {
    for (const htmlFirst of [true, false]) {
      for (const refuse of [false, true]) {
        const fake = makeClipboard();
        const session = createClipboardSession(fake);
        const [first, last] = htmlFirst ? ["HTML", "text"] : ["text", "HTML"];
        const events = [];
        const { promise, resolve } = Promise.withResolvers();
        const write = async (kind) => {
          events.push(kind);
          if (kind === first) {
            await promise;
            if (refuse) throw new DOMException("refused", "NotAllowedError");
          }
          events.push("done");
        };
        fake.clipboard.write = () => write("HTML");
        fake.clipboard.writeText = () => write("text");
        const input = (kind) => ({
          toString() {
            events.push(`prepare ${kind}`);
            return "x";
          },
        });
        const copy = (kind) => kind === "HTML"
          ? session.writeHtml(input(kind), GRANTED)
          : session.writeText(input(kind), GRANTED);
        const calls = [copy(first), copy(last)];
        expect(events).toEqual([`prepare ${first}`, first]);
        resolve();
        const replies = await Promise.allSettled(calls);
        expect(replies.map((r) => r.status)).toEqual([refuse ? "rejected" : "fulfilled", "fulfilled"]);
        expect(events.slice(-3)).toEqual([`prepare ${last}`, last, "done"]);
      }
    }
  });

  test("destroy cancels a queued copy before it reaches the browser", async () => {
    const fake = makeClipboard();
    const session = createClipboardSession(fake);
    const first = session.writeText("first", GRANTED);
    const queued = session.writeHtml("late", GRANTED);
    session.destroy();
    await first;
    await expect(queued).rejects.toMatchObject({ code: "SESSION_DESTROYED" });
    expect(fake.touches).toEqual(["writeText"]);
  });

  test("HTML carries the same plain text as the Apple clipboard", async () => {
    const fake = makeClipboard();
    const session = createClipboardSession(fake);
    const cases = VECTORS.html.filter((v) => v.plain !== undefined);
    expect(cases.length).toBeGreaterThanOrEqual(7);
    for (const { input, plain } of cases) {
      await session.writeHtml(input, GRANTED);
      const blob = await fake.items.pop().entries["text/plain"];
      expect(await blob.text()).toBe(plain);
    }
  });

  test("seeded: the non-standard writeHtml branch is refused", async () => {
    const seeded = await mutated("write-html", [[
      'await writeItem(clipboard, "writeHtml",',
      'if (typeof clipboard?.writeHtml === "function") await clipboard.writeHtml(clean); else await writeItem(clipboard, "writeHtml",',
    ]]);
    expect(await htmlUsesClipboardItem(seeded)).toBe(false);
  });

  test("seeded: keeping the reading in plain text fails the clipboard item check", async () => {
    const seeded = await mutated("ruby-reading", [["if (annotationDepth) continue;", ""]]);
    expect(await htmlUsesClipboardItem(seeded)).toBe(false);
  });

  test("seeded: an HTML-only clipboard item fails the plain-text check", async () => {
    const seeded = await mutated("no-plain", [[', "text/plain": plain }', " }"]]);
    expect(await htmlUsesClipboardItem(seeded)).toBe(false);
  });

  test("a plain-text field gets the text that writeHtml names", async () => {
    const env = makeClipboard();
    const session = createClipboardSession(env);
    expect(await session.writeHtml("<b>Tea</b><script>x</script>", GRANTED, "*Tea*")).toBe("<b>Tea</b>");
    expect(await written(env)).toEqual({ "text/html": "<b>Tea</b>", "text/plain": "*Tea*" });
  });

  test("an address answers every shared vector", async () => {
    const links = JSON.parse(readFileSync(new URL("../vectors/link.json", import.meta.url), "utf8"));
    for (const { name, url, title, html, error } of links) {
      const env = makeClipboard();
      const wrote = createClipboardSession(env).writeUrl(url, title ?? null, GRANTED);
      const got = await wrote.then(() => written(env), (err) => err.code);
      const wanted = error ?? { "text/plain": url, ...(html && { "text/html": html }) };
      expect([name, got]).toEqual([name, wanted]);
    }
  });

  test("writes a sanitized PNG as an image/png item and refuses an invalid one", async () => {
    const fake = makeClipboard();
    const session = createClipboardSession(fake);
    const v = VECTORS.png[0];
    await session.writePng(vectorPng(v), GRANTED);
    const blob = await fake.items[0].entries["image/png"];
    expect(mediaType(blob)).toBe("image/png");
    expect(Buffer.from(await blob.arrayBuffer()).equals(Buffer.from(vectorExpected(v).bytes))).toBe(true);
    await expect(session.writePng(vectorPng(VECTORS.png[3]), GRANTED)).rejects.toMatchObject({ code: "INVALID_PNG", message: "MISSING_IHDR" });
    await expect(session.writePng("not bytes", GRANTED)).rejects.toMatchObject({ code: "INVALID_ARGUMENT" });
    expect(fake.touches).toEqual(["write"]);
  });

  test("copies a picture of the app as a PNG without its metadata", async () => {
    const png = pictures({ body: BADGE });
    expect(await png.copy("assets/badge.png")).toBeNull();
    for (const spelling of ["./assets/badge.png", "/assets/badge.png", "assets/badge.png?v=1#top"]) {
      expect(await png.copy(spelling)).toBeNull();
    }
    expect(png.fetched).toEqual([...Array(3).fill("/a/badge.1234.png"), "/a/badge.1234.png?v=1#top"]);
    expect([png.drawn, png.opened, png.closed]).toEqual([0, 4, 4]);
    expect(png.fake.items[0].promisedAtConstruction).toBe(true);
    const copied = async ({ fake }) => Buffer.from(await (await fake.items.at(-1).entries["image/png"]).arrayBuffer());
    expect(await copied(png)).toEqual(Buffer.from(sanitizePng(BADGE)));

    // Only drawing turns a PNG as its EXIF data says.
    const turned = pictures({ body: TURNED });
    expect(await turned.copy("a")).toBeNull();
    expect(turned.drawn).toBe(1);

    // The browser draws any other picture. Its PNG passes the sanitizer too.
    const jpeg = pictures({ body: "a photo" });
    expect(await jpeg.copy("https://example.org/a.jpg")).toBeNull();
    expect(jpeg.fetched).toEqual(["https://example.org/a.jpg"]);
    expect([jpeg.drawn, jpeg.closed]).toEqual([1, 1]);
    expect(await copied(jpeg)).toEqual(Buffer.from(vectorExpected(METADATA_VECTOR).bytes));
  });

  test("a picture that cannot be copied has its reason", async () => {
    const header = vectorPng(METADATA_VECTOR);
    new DataView(header.buffer, header.byteOffset).setUint32(16, 64_000_001);
    new DataView(header.buffer, header.byteOffset).setUint32(20, 1);
    for (const [code, options] of [
      ["UNREADABLE_SOURCE", { fails: true }],
      ["UNREADABLE_SOURCE", { status: 404 }],
      ["INVALID_IMAGE", { body: "a text", bitmap: null }],
      ["INVALID_IMAGE", { bitmap: null }],
      ["INVALID_IMAGE", { body: vectorPng(METADATA_VECTOR).subarray(0, 40) }],
      ["PAYLOAD_TOO_LARGE", { body: header }],
      ["PAYLOAD_TOO_LARGE", { body: "a photo", bitmap: { width: 8000, height: 8001 } }],
      ["PAYLOAD_TOO_LARGE", { body: "a photo", canvas: null }],
      ["PAYLOAD_TOO_LARGE", { body: "a photo", maxBytes: 6 }],
      ["GRANT_DENIED", { grants: "" }],
    ]) {
      const picture = pictures(options);
      expect([options, await picture.copy("a")]).toEqual([options, { error: code }]);
      expect(picture.fake.items.length).toBe(0);
    }
  });

  test("stops reading a picture at the limit", async () => {
    let sent = 0;
    const body = new ReadableStream({ pull(stream) {
      sent += 1;
      if (sent === 100) stream.close();
      else stream.enqueue(new Uint8Array(1000));
    } });
    expect(await pictures({ body, maxBytes: 3000 }).copy("a")).toEqual({ error: "PAYLOAD_TOO_LARGE" });
    expect(sent).toBeLessThan(10);
  });

  test("seeded: a picture that skips the sanitizer keeps its metadata", async () => {
    const mod = await mutated("raw picture", [["return sanitizePng(png, maxBytes);", "return png;"]]);
    const raw = pictures({ mod });
    expect(await raw.copy("a")).toBeNull();
    expect(await raw.fake.last("image/png")).toContain("tEXt");
  });

  test("seeded: a write that waits for the picture has lost the press", async () => {
    const mod = await mutated("late write", [["await clipboard.write([new ClipboardItemCtor({ \"image/png\": png })]);", "await clipboard.write([new ClipboardItemCtor({ \"image/png\": await png })]);"]]);
    const askedBeforeThePicture = async (options) => {
      const loading = Promise.withResolvers();
      const picture = pictures({ ...options, loading: loading.promise });
      const copying = picture.copy("a");
      while (picture.fetched.length === 0) await Promise.resolve();
      const { asked } = picture;
      loading.resolve();
      expect(await copying).toBeNull();
      return asked;
    };
    expect(await askedBeforeThePicture({})).toBe(1);
    expect(await askedBeforeThePicture({ mod })).toBe(0);
  });

  test("enforces the payload cap on reads and writes, isolates sessions, and refuses after destroy", async () => {
    const a = makeClipboard();
    const b = makeClipboard();
    const sA = createClipboardSession({ ...a, maxBytes: 16 });
    const sB = createClipboardSession({ ...b, maxBytes: 64 });
    await expect(sA.writeText("01234567890123456789", GRANTED)).rejects.toMatchObject({ code: "PAYLOAD_TOO_LARGE" });
    await sB.writeText("01234567890123456789", GRANTED);
    await a.clipboard.writeText("01234567890123456789");
    await expect(sA.readText(GRANTED)).rejects.toMatchObject({ code: "PAYLOAD_TOO_LARGE" });
    await sA.writeText("alpha", GRANTED);
    expect(await sA.readText(GRANTED)).toEqual({ text: "alpha" });
    sA.destroy();
    await expect(sA.readText(GRANTED)).rejects.toMatchObject({ code: "SESSION_DESTROYED" });
    expect(await sB.readText(GRANTED)).toEqual({ text: "01234567890123456789" });
    expect(Object.keys(sB).filter((k) => k.endsWith("ForTest"))).toEqual([]);
  });
});

describe("@exact/clipboard web pasted pictures", () => {
  test("a pasted PNG keeps its pixels and loses its metadata", async () => {
    const page = pasting([{ "text/html": "<img>", "image/png": BADGE }]);
    const picture = await page.app.readImage();
    expect(picture).toEqual({ path: "blob:0", type: "image/png", width: 2, height: 1 });
    expect(await page.file(picture.path)).toEqual(Buffer.from(sanitizePng(BADGE)));
    expect(page.drawn).toBe(0);
  });

  test("another kind of picture becomes a PNG, and a PNG comes first", async () => {
    const jpeg = pasting([{ "text/plain": "Tea" }, { "image/jpeg": "a photo" }]);
    const picture = await jpeg.app.readImage();
    expect(await jpeg.file(picture.path)).toEqual(Buffer.from(vectorExpected(METADATA_VECTOR).bytes));
    expect(jpeg.drawn).toBe(1);

    const both = pasting([{ "image/jpeg": "a photo", "image/png": BADGE }]);
    expect((await both.app.readImage()).width).toBe(2);
    expect(both.drawn).toBe(0);
    const spare = pasting([{ "image/png": "broken", "image/jpeg": "a photo" }]);
    expect((await spare.app.readImage()).type).toBe("image/png");
  });

  test("a picture that the browser cannot give leaves the next one to try", async () => {
    const gone = new DOMException("no data", "NotFoundError");
    for (const items of [[{ "image/png": gone, "image/jpeg": "a photo" }], [{ "image/png": gone }, { "image/png": BADGE }]]) {
      expect((await pasting(items).app.readImage()).type).toBe("image/png");
    }
    expect(await pasting([{ "image/png": gone }]).app.readImage()).toEqual({ error: "UNAVAILABLE" });
    const denied = new DOMException("denied", "NotAllowedError");
    expect(await pasting([{ "image/png": denied, "image/jpeg": "a photo" }]).app.readImage()).toEqual({ error: "PermissionDenied" });
  });

  test("a session over the globals of a page pastes a picture", async () => {
    const page = pasting([{ "image/png": BADGE }]);
    const session = createClipboardSession(page.host);
    expect((await session.readImage(GRANTED)).path).toBe("blob:0");
    session.destroy();
    expect(page.live.size).toBe(0);
  });

  test("a clipboard without a picture answers empty fields", async () => {
    for (const items of [[], [{ "text/plain": "Tea", "text/html": "<b>Tea</b>" }], [{ "image/svg+xml": "<svg/>" }]]) {
      const page = pasting(items);
      expect(await page.app.readImage()).toEqual(NO_PICTURE);
      expect(page.live.size).toBe(0);
    }
  });

  test("a picture that cannot be pasted has its reason", async () => {
    const photo = [{ "image/jpeg": "a photo" }];
    for (const [error, items, options, reads] of [
      ["PermissionDenied", new DOMException("denied", "NotAllowedError"), {}, 1],
      ["UNAVAILABLE", photo, { secure: false }, 0],
      ["GRANT_DENIED", photo, { grants: "clipboard.write" }, 0],
      ["USER_ACTIVATION_REQUIRED", photo, { active: false }, 0],
      ["INVALID_IMAGE", [{ "image/png": "broken" }], {}, 1],
      ["PAYLOAD_TOO_LARGE", photo, { bitmap: { width: 8000, height: 8001 } }, 1],
    ]) {
      const page = pasting(items, options);
      expect([error, await page.app.readImage(), page.reads, page.live.size]).toEqual([error, { error }, reads, 0]);
    }
    const large = { types: ["image/png"], getType: async () => ({ size: 65 << 20 }) };
    const session = createClipboardSession({ clipboard: { read: async () => [large] } });
    await expect(session.readImage(GRANTED)).rejects.toMatchObject({ code: "PAYLOAD_TOO_LARGE" });
  });

  test("the read starts inside the press", async () => {
    const calls = async (mod) => {
      const page = pasting([{ "image/png": BADGE }], { mod });
      const reading = page.app.readImage();
      const { reads } = page;
      await reading;
      return reads;
    };
    expect(await calls(clipboardModule)).toBe(1);
    const late = await mutated("late read", [["await firstPicture(await clipboard.read(), env, maxBytes)", "await firstPicture(await Promise.resolve().then(() => clipboard.read()), env, maxBytes)"]]);
    expect(await calls(late)).toBe(0);
  });

  test("a paste does not wait for an earlier copy", async () => {
    const page = pasting([{ "image/png": BADGE }]);
    const copying = Promise.withResolvers();
    page.host.navigator.clipboard.writeText = () => copying.promise;
    const host = modules({}, { clipboard: async () => ({ implementation: (context) => implementation(context, page.host) }) }, {}, {}, { grants: GRANTED.grants });
    await host.call("clipboard", "readImage");
    const copied = host.call("clipboard", "writeText", [{ text: "Tea" }]);
    const reading = host.call("clipboard", "readImage");
    // The task of the press ends here.
    await new Promise((done) => setTimeout(done));
    const { reads } = page;
    copying.resolve();
    expect((await reading).path).toBe("blob:1");
    expect(await copied).toBe(null);
    expect(reads).toBe(2);
  });

  test("the session revokes its pictures, and a paste that ends later leaves none", async () => {
    const page = pasting([{ "image/png": BADGE }]);
    await page.app.readImage();
    await page.app.readImage();
    expect(page.live.size).toBe(2);
    page.app.destroy();
    expect(page.live.size).toBe(0);

    const decoding = Promise.withResolvers();
    const closed = pasting([{ "image/png": BADGE }], { decoding: decoding.promise });
    const reading = closed.app.readImage();
    closed.app.destroy();
    decoding.resolve();
    expect(await reading).toEqual({ error: "SESSION_DESTROYED" });
    const given = pasting([{ "image/png": BADGE }]);
    expect(await given.app.readImage(undefined, AbortSignal.abort())).toEqual({ error: "UNAVAILABLE" });
    expect([closed.live.size, given.live.size]).toEqual([0, 0]);
  });
});

describe("@exact/clipboard web implementation", () => {
  test("an empty clipboard reads as no text", async () => {
    const fake = makeClipboard();
    const session = createClipboardSession(fake);
    // `navigator.clipboard.readText()` answers "" when the clipboard holds no text.
    await fake.clipboard.writeText("");
    expect(await session.readText(GRANTED)).toEqual({ text: null });
    await fake.clipboard.writeText(" ");
    expect(await session.readText(GRANTED)).toEqual({ text: " " });
  });

  test("derives the call context from grants, foreground and user activation", async () => {
    const fake = makeClipboard();
    let shown = true;
    const host = {
      navigator: { clipboard: fake.clipboard, userActivation: { isActive: true } },
      ClipboardItem: fake.ClipboardItem,
      Blob,
    };
    const impl = implementation({ grants: "clipboard.read\nclipboard.write", foreground: () => shown }, host);
    for (const option of [{ expiresIn: 1000 }, { localOnly: true }]) {
      expect(await impl.writeHtml({ html: "private", ...option })).toEqual({ error: "UNAVAILABLE" });
      expect(await impl.writeText({ text: "private", ...option })).toEqual({ error: "UNAVAILABLE" });
    }
    expect(await impl.writeText({ text: "hi", sensitive: true }, { origin: "app" })).toBe(null);
    expect(await impl.readText({}, { origin: "app" })).toEqual({ text: "hi" });
    expect(await impl.writeHtml({ html: "<b onclick=x>b</b>" })).toBe("<b>b</b>");
    expect(await fake.last("text/plain")).toBe("b");
    expect(await impl.writeHtml({ html: "<b>b</b>", text: "bold", sensitive: true })).toBe("<b>b</b>");
    expect(await fake.last("text/plain")).toBe("bold");
    host.navigator.userActivation.isActive = false;
    expect(await impl.readText({})).toEqual({ error: "USER_ACTIVATION_REQUIRED" });
    shown = false;
    expect(await impl.writeText({ text: "bg" })).toEqual({ error: "FOREGROUND_REQUIRED" });
    const ungranted = implementation({ grants: "", foreground: () => true }, host);
    expect(await ungranted.writeText({ text: "no" })).toEqual({ error: "GRANT_DENIED" });
    impl.destroy();
    expect(await impl.writeText({ text: "late" })).toEqual({ error: "SESSION_DESTROYED" });
    expect(fake.touches).toEqual(["writeText", "readText", "write", "write"]);
  });

  test("a queued copy checks that the page is still in front", async () => {
    const fake = makeClipboard();
    let visible = true;
    const impl = implementation({ grants: "clipboard.write", foreground: () => visible }, {
      navigator: { clipboard: fake.clipboard }, ClipboardItem: fake.ClipboardItem,
    });
    const first = impl.writeText({ text: "first" });
    const queued = impl.writeHtml({ html: "late" });
    visible = false;
    expect(await first).toBeNull();
    expect(await queued).toEqual({ error: "FOREGROUND_REQUIRED" });
    expect(fake.touches).toEqual(["writeText"]);
  });

  test("a browser's refusal answers a string code, never its numeric legacy code", async () => {
    const refusing = (name) => {
      const refuse = async () => {
        throw new DOMException("refused", name);
      };
      const clipboard = { readText: refuse, writeText: refuse, write: refuse };
      const host = { navigator: { clipboard, userActivation: { isActive: true } }, ClipboardItem: makeClipboard().ClipboardItem, Blob };
      return implementation({ grants: "clipboard.read\nclipboard.write", foreground: () => true }, host);
    };
    expect(new DOMException("", "NotAllowedError").code).toBe(0);
    const denied = refusing("NotAllowedError");
    expect(await denied.readText()).toEqual({ error: "PermissionDenied" });
    expect(await denied.writeText({ text: "x" })).toEqual({ error: "PERMISSION_DENIED" });
    expect(await denied.writeHtml({ html: "<b>x</b>" })).toEqual({ error: "PERMISSION_DENIED" });
    expect(await refusing("DataError").readText()).toEqual({ error: "UNAVAILABLE" });
  });

  test("runs on the real globals and refuses without throwing", async () => {
    const impl = implementation({ grants: "clipboard.read\nclipboard.write", foreground: () => true });
    const answers = await Promise.all([impl.readText({}), impl.writeText({ text: "x" }), impl.writeHtml({ html: "<b>x</b>" })]);
    for (const answer of answers) expect(typeof answer?.error).toBe("string");
    const background = implementation({ grants: "clipboard.write", foreground: () => false });
    expect(await background.writeText({ text: "x" })).toEqual({ error: "FOREGROUND_REQUIRED" });
  });
});

/**
 * Reads of `navigator.clipboard` through `implementation`: refused calls (no grant,
 * background, no activation) first, then one admitted write. The getter throws, so a
 * read during construction or a refusal fails the call; an admitted call reads it once.
 */
async function clipboardReadsThroughImplementation(mod) {
  const fake = makeClipboard();
  let reads = 0;
  let admitting = false;
  const navigator = { userActivation: { isActive: false } };
  Object.defineProperty(navigator, "clipboard", {
    get() {
      reads += 1;
      if (!admitting) throw new Error("navigator.clipboard read before admission");
      return fake.clipboard;
    },
  });
  const host = { navigator, ClipboardItem: fake.ClipboardItem, Blob };
  let shown = true;
  const refusals = [];
  const ungranted = mod.implementation({ grants: "", foreground: () => shown }, host);
  refusals.push(await ungranted.writeText({ text: "no" }));
  const impl = mod.implementation({ grants: "clipboard.read\nclipboard.write", foreground: () => shown }, host);
  refusals.push(await impl.readText({}));
  shown = false;
  refusals.push(await impl.writeText({ text: "bg" }));
  const readsWhileRefused = reads;
  shown = true;
  admitting = true;
  const admitted = await impl.writeText({ text: "yes" });
  return { refusals, readsWhileRefused, admitted, reads, touches: fake.touches };
}

const POLICY_HTML_PROBE = "<b>x</b><script>evil()</script>";

/** What a later session's sanitizers answer: the HTML probe and the metadata-stripping PNG vector. */
function policyAnswers(mod) {
  let png;
  try {
    png = Buffer.from(mod.sanitizePng(vectorPng(METADATA_VECTOR))).toString("hex");
  } catch (err) {
    png = `error ${err.code}`;
  }
  return `${mod.sanitizeHtml(POLICY_HTML_PROBE)}|${png}`;
}

/** Widens a set or list export with metadata chunk types and a dropped tag. */
function widen(value) {
  for (const name of ["tEXt", "iTXt", "zTXt", "eXIf", "script"]) {
    if (typeof value.add === "function") value.add(name);
    else if (Array.isArray(value)) value.push(name);
  }
}

function clear(value) {
  if (typeof value.clear === "function") value.clear();
  else if (Array.isArray(value)) value.length = 0;
}

/** Exports whose widening or clearing changes what a later session's sanitizers answer. */
async function mutablePolicyExports(mod) {
  const before = policyAnswers(mod);
  const widened = [];
  for (const [name, value] of Object.entries(mod)) {
    if (value === null || typeof value !== "object") continue;
    for (const mutate of [widen, clear]) {
      try {
        mutate(value);
      } catch {
        continue;
      }
      if (policyAnswers(mod) !== before) {
        widened.push(name);
        break;
      }
    }
  }
  return widened;
}

/** True when `mod`'s PNG sanitizer keeps the metadata vector's `tEXt` or `eXIf` chunk. */
function keepsPngMetadata(mod) {
  const kept = Buffer.from(mod.sanitizePng(vectorPng(METADATA_VECTOR))).toString("latin1");
  return kept.includes("tEXt") || kept.includes("eXIf");
}

describe("@exact/clipboard web policy and clipboard reads", () => {
  test("navigator.clipboard is read only after a call is admitted", async () => {
    const got = await clipboardReadsThroughImplementation(clipboardModule);
    expect(got.refusals).toEqual([
      { error: "GRANT_DENIED" },
      { error: "USER_ACTIVATION_REQUIRED" },
      { error: "FOREGROUND_REQUIRED" },
    ]);
    expect(got.readsWhileRefused).toBe(0);
    expect(got.admitted).toBe(null);
    expect(got.reads).toBe(1);
    expect(got.touches).toEqual(["writeText"]);
  });

  test("seeded: reading navigator.clipboard while constructing the session is refused", async () => {
    const seeded = await mutated("eager-clipboard", [[
      "get clipboard() {\n      return host.navigator?.clipboard ?? null;\n    },",
      "clipboard: host.navigator?.clipboard ?? null,",
    ]]);
    await expect(clipboardReadsThroughImplementation(seeded)).rejects.toThrow("read before admission");
  });

  test("no export can widen the sanitizer policy of later sessions", async () => {
    expect(await mutablePolicyExports(clipboardModule)).toEqual([]);
    expect(clipboardModule.sanitizeHtml(POLICY_HTML_PROBE)).toBe("<b>x</b>");
    for (const name of ["ALLOWED_PNG_CHUNKS", "ALLOWED_TAGS", "DROP_BODY_TAGS"]) {
      expect(name in clipboardModule).toBe(false);
    }
    expect(keepsPngMetadata(clipboardModule)).toBe(false);
    expect(vectorMismatches({ html: [], png: [METADATA_VECTOR] }, clipboardModule)).toEqual([]);
  });

  test("seeded: an exported PNG chunk allowlist lets a caller keep tEXt for later sessions", async () => {
    const seeded = await mutated("exported-png-chunks", [
      ["const ALLOWED_PNG_CHUNKS = new Set([", "export const ALLOWED_PNG_CHUNKS = new Set(["],
    ]);
    expect(keepsPngMetadata(seeded)).toBe(false);
    expect(await mutablePolicyExports(seeded)).toEqual(["ALLOWED_PNG_CHUNKS"]);
    expect(keepsPngMetadata(seeded)).toBe(true);
  });

  test("seeded: exported allowlist sets are refused", async () => {
    const seeded = await mutated("exported-policy", [
      ["const ALLOWED_TAGS = new Set([", "export const ALLOWED_TAGS = new Set(["],
      ["const DROP_BODY_TAGS = new Set([", "export const DROP_BODY_TAGS = new Set(["],
    ]);
    expect(await mutablePolicyExports(seeded)).toEqual(["ALLOWED_TAGS", "DROP_BODY_TAGS"]);
  });
});
