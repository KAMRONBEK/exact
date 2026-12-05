import { host, root, views, authoredDisabled, motion, focusAutofocus, messageFrames, retiredViews, writeIn, now, moduleReady, messageViews, focus, compositionFlush, composing, heldValues, markupPending, iframeLoading, frameNav, loadAfterPaint, log, track, documentsGlue, agentMode, picker, inflight, encoder, keyChord, notifyKeyboardGeometry } from "../glue.js";
import { guestMessageAuthorized, scrollDrag, pageScroller, scrollPort, sourceField, controlEvent, onSelection, inertAncestor } from "../navigation.js";
import { send } from "./commit.js";
import { writeValue, syncMarkup, imageEvents } from "./views.js";
import { loadOnce } from '../load-once.js';

const PRE_INPUT_GUARD = Symbol.for("exact.preInputDropGuard");
const EARLY_STATE = Symbol.for("exact.earlyDragState");
const RETIRE_EARLY = Symbol.for("exact.retireEarlyDrag");
const LAST_DROP_OUTCOME = Symbol.for("exact.lastDropOutcome");
const EARLY_COPY_ALLOWED = new Set(["copy", "copyLink", "copyMove", "all", "uninitialized"]);
const EARLY_TEXT_CONTROL = ':is(input:is(:not([type]),[type=text i],[type=search i],[type=url i],[type=tel i],[type=email i],[type=password i],[type=number i]),textarea):not(:disabled,[readonly])';
const EARLY_CE = ':is([contenteditable=""],[contenteditable="true" i],[contenteditable="plaintext-only" i]):not(:disabled,[readonly])';
const EARLY_IANA_FAMILIES = new Set(["application", "audio", "font", "haptics", "image", "message", "model", "multipart", "text", "video"]);
const EARLY_FILE_MIME_RE = /^(?:application|audio|font|haptics|image|message|model|multipart|text|video)\/(?:\*|[a-z0-9][a-z0-9.+-]*)$/;
const EARLY_CUSTOM_RE = /^x-exact\/[a-z0-9][a-z0-9.-]*$/;
const earlyIsOfferFileMime = (m) => { const s = m.indexOf("/"); return s > 0 && EARLY_IANA_FAMILIES.has(m.slice(0, s)) && s + 1 < m.length; };
const EARLY_EXT_MIMES = {
  txt: "text/plain", text: "text/plain", log: "text/plain", md: "text/markdown", markdown: "text/markdown",
  html: "text/html", htm: "text/html", csv: "text/csv", tsv: "text/tab-separated-values", css: "text/css",
  json: "application/json", xml: "application/xml", xhtml: "application/xhtml+xml", yaml: "application/yaml", yml: "application/yaml",
  pdf: "application/pdf", zip: "application/zip",
  png: "image/png", jpg: "image/jpeg", jpeg: "image/jpeg", gif: "image/gif", webp: "image/webp", avif: "image/avif",
  svg: "image/svg+xml", heic: "image/heic", heif: "image/heif", tif: "image/tiff", tiff: "image/tiff", bmp: "image/bmp", ico: "image/vnd.microsoft.icon",
  mp4: "video/mp4", mov: "video/quicktime", m4v: "video/x-m4v", webm: "video/webm",
  m4a: "audio/mp4", mp3: "audio/mpeg", wav: "audio/wav", ogg: "audio/ogg", flac: "audio/flac",
};
const earlyAsciiLower = (s) => s.replace(/[A-Z]/g, (c) => String.fromCharCode(c.charCodeAt(0) + 32));
const earlyTrimLower = (s) => earlyAsciiLower(s.replace(/^[\t\n\x0c\r ]+|[\t\n\x0c\r ]+$/g, ""));
function earlyIsWellFormed(s) {
  if (typeof s !== "string") return false;
  if (typeof s.isWellFormed === "function") return s.isWellFormed();
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i);
    if (c >= 0xd800 && c <= 0xdbff) {
      if (i + 1 >= s.length || s.charCodeAt(i + 1) < 0xdc00 || s.charCodeAt(i + 1) > 0xdfff) return false;
      i++;
    } else if (c >= 0xdc00 && c <= 0xdfff) return false;
  }
  return true;
}
const earlyIsHtml = (el) => !el.namespaceURI || el.namespaceURI === "http://www.w3.org/1999/xhtml";
const earlyIsEditableHtml = (el) => Boolean(el && earlyIsHtml(el) && (typeof el.isContentEditable === "boolean" ? el.isContentEditable : el.matches?.(EARLY_CE)));
function earlyEditableFieldAt(hit) {
  if (!hit) return null;
  const el = hit.nodeType === 3 ? hit.parentElement : hit;
  if (!el) return null;
  const control = el.closest?.(EARLY_TEXT_CONTROL) ?? null;
  if (control) return control;
  let cur = el;
  while (cur && (cur.nodeType == null || cur.nodeType === 1) && !earlyIsHtml(cur)) cur = cur.parentElement ?? cur.parentNode;
  if (!cur || (cur.nodeType != null && cur.nodeType !== 1) || !earlyIsEditableHtml(cur)) return null;
  let parent = cur.parentElement ?? cur.parentNode;
  while (parent && (parent.nodeType == null || parent.nodeType === 1)) {
    if (!earlyIsHtml(parent)) { parent = parent.parentElement ?? parent.parentNode; continue; }
    if (!earlyIsEditableHtml(parent)) break;
    cur = parent;
    parent = cur.parentElement ?? cur.parentNode;
  }
  return cur;
}
function earlyMime(file, entryType) {
  const raw = earlyTrimLower(String(file?.type || entryType || "").split(";")[0]);
  if (raw) return raw;
  const name = String(file?.name ?? ""), dot = name.lastIndexOf(".");
  if (dot > 0 && dot < name.length - 1) {
    const ext = earlyAsciiLower(name.slice(dot + 1));
    if (Object.hasOwn(EARLY_EXT_MIMES, ext)) return EARLY_EXT_MIMES[ext];
  }
  return file ? "application/octet-stream" : "";
}
function earlyIsDir(item) {
  try { return Boolean(item?.webkitGetAsEntry?.()?.isDirectory); } catch { return false; }
}
const earlyIsFileTok = (p) => p === "files" || (EARLY_FILE_MIME_RE.test(p) && p !== "text/plain" && p !== "text/uri-list");
const earlyIsValidTok = (p) => p === "text/plain" || p === "text/uri-list" || earlyIsFileTok(p) || (EARLY_CUSTOM_RE.test(p) && p.length <= 100);
const earlyDropRefused = (globalThis[Symbol.for("exact.dropRefused")] ??= new WeakMap());
function earlyLogRefusal(el, line) {
  let seen = earlyDropRefused.get(el);
  if (!seen) earlyDropRefused.set(el, seen = new Set());
  if (seen.has(line)) return;
  seen.add(line);
  log(line);
}
function earlyParseAccept(el) {
  const raw = el.getAttribute?.("data-dropaccept");
  if (raw == null) return { kind: "omitted", tokens: [] };
  if (!earlyTrimLower(raw)) return { kind: "none", tokens: [] };
  const parts = raw.split(",").map(earlyTrimLower);
  if (parts.includes("none")) {
    if (parts.length > 1) earlyLogRefusal(el, "dropAccept: refused: `none` cannot be combined with other tokens");
    return { kind: "none", tokens: [] };
  }
  const tokens = [];
  for (const p of parts) {
    if (!p) earlyLogRefusal(el, "dropAccept: refused: empty token");
    else if (earlyIsValidTok(p)) { if (!tokens.includes(p)) tokens.push(p); }
    else earlyLogRefusal(el, `dropAccept: refused: invalid token ${JSON.stringify(p)}`);
  }
  return tokens.length ? { kind: "tokens", tokens } : { kind: "none", tokens: [] };
}
function earlyRejectSet(el) {
  const raw = el.getAttribute?.("data-dropreject");
  if (!raw || !raw.endsWith("\n")) return [];
  try { return raw.slice(0, -1).split("\n").map(decodeURIComponent); } catch { return []; }
}
function earlyMatchesFileToken(tok, mime) {
  if (tok === "files") return true;
  if (!mime) return false;
  if (tok.endsWith("/*")) {
    const s = mime.indexOf("/");
    return s > 0 && mime.slice(0, s + 1) === tok.slice(0, -1) && s + 1 < mime.length;
  }
  return mime === tok;
}
function earlyDragLine(el, e) {
  const r = el.getBoundingClientRect(), cs = getComputedStyle(el);
  const sx = el.offsetWidth ? r.width / el.offsetWidth : 1, sy = el.offsetHeight ? r.height / el.offsetHeight : 1;
  const x = (e.clientX - r.left) / (sx || 1) - parseFloat(cs.borderLeftWidth) - parseFloat(cs.paddingLeft);
  const y = (e.clientY - r.top) / (sy || 1) - parseFloat(cs.borderTopWidth) - parseFloat(cs.paddingTop);
  const mods = (e.shiftKey ? "Shift+" : "") + (e.ctrlKey ? "Control+" : "") + (e.altKey ? "Alt+" : "") + (e.metaKey ? "Meta+" : "");
  return `${x},${y},${e.clientX},${e.clientY},${mods}`;
}
function earlyEndLift(lift) {
  const s = globalThis[Symbol.for("exact.pageDrag")];
  if (!lift || s?.activeLift !== lift) return;
  s.activeLift = null;
  const cleanup = lift.cleanup;
  lift.startEvent = null;
  lift.source = null;
  lift.node = null;
  lift.presenterId = null;
  lift.cleanup = null;
  cleanup?.();
}
function earlyVerifiedLift(ev, dt) {
  if (ev.isTrusted === false || ev.exactProbe) return null;
  const s = globalThis[Symbol.for("exact.pageDrag")];
  const lift = s?.activeLift;
  if (!lift) return null;
  if (!lift.confirmed) {
    if (lift.startEvent?.defaultPrevented || (lift.startEvent && !lift.restored)) {
      earlyEndLift(lift);
      return null;
    }
    lift.confirmed = true;
    lift.startEvent = null;
  }
  const allowed = dt?.effectAllowed;
  if (allowed && allowed !== "copy" && allowed !== "uninitialized") return null;
  const types = [...(dt?.types ?? [])];
  const rawItems = dt?.items ? [...dt.items] : [];
  if (types.includes("Files") || rawItems.some((i) => i?.kind === "file")) return null;
  if (lift.hasText && !types.includes("text/plain")) return null;
  if ((lift.hasUrl || lift.filesMeta?.length) && !types.includes("text/uri-list")) return null;
  const customStrings = rawItems.filter((i) => i?.kind === "string" && typeof i.type === "string" && EARLY_CUSTOM_RE.test(i.type) && i.type.length <= 100).map((i) => i.type);
  if (lift.customType) {
    if (!customStrings.includes(lift.customType) || customStrings.some((ty) => ty !== lift.customType)) return null;
  } else if (customStrings.length > 0 || types.some((ty) => typeof ty === "string" && EARLY_CUSTOM_RE.test(ty) && ty.length <= 100)) {
    return null;
  }
  return lift;
}
function earlyIsSameLiftSource(lift, el) {
  if (!lift || !el || lift.node == null || el !== lift.node) return false;
  if (lift.presenterId != null && el.ownerDocument != null && lift.presenterId !== el.ownerDocument) return false;
  if (lift.nodeId != null && el.dataset?.view !== lift.nodeId) return false;
  return (lift.incarnation ?? 0) === (el.exactIncarnation ?? 0);
}
function earlyOwnFiles(dt, lift) {
  if (!lift?.filesMeta?.length) return [];
  const urls = new Set((dt?.getData?.("text/uri-list") || "").split(/\r?\n/).map((l) => l.trim()).filter((l) => l && !l.startsWith("#")));
  return lift.filesMeta.filter((f) => urls.has(f.href));
}
function earlyDeliverDrop(el, e, info, { fire, live, track: trackFn, glue, say }) {
  e.preventDefault();
  e.stopPropagation();
  e.exactTaken = true;
  const dt = e.dataTransfer;
  const at = info.line ?? earlyDragLine(el, e);
  let lift = info.lift;
  let text = "", url = "", dropTypes = [], admittedCustom = [], handles = [], entries = [], files = [], filteredOwn = [];
  const isOmitted = info.rule.kind === "omitted";
  const toks = info.rule.tokens;
  const allowDirs = isOmitted || toks.includes("files");
  try {
    const rawItems = dt?.items ? [...dt.items] : [];
    const fileItems = rawItems.filter((i) => i?.kind === "file");
    const stringItems = rawItems.filter((i) => i?.kind === "string");
    const dtFiles = dt?.files ? [...dt.files] : [];
    const dtTypes = [...(dt?.types ?? [])];
    const allowText = isOmitted || toks.includes("text/plain");
    const allowUrl = isOmitted || toks.includes("text/uri-list");
    const allowFiles = isOmitted || toks.some(earlyIsFileTok);
    const own = !fileItems.length && !dtFiles.length && (allowFiles || allowUrl) ? earlyOwnFiles(dt, lift) : [];
    const whole = (s) => s.toWellFormed?.() ?? s;
    text = allowText ? whole(dt?.getData?.("text/plain") || "") : "";
    if (allowUrl) {
      const ownCounts = new Map();
      for (const f of own) ownCounts.set(f.href, (ownCounts.get(f.href) ?? 0) + 1);
      const uriLines = (dt?.getData?.("text/uri-list") || "").split(/\r?\n/).map((l) => l.trim()).filter((l) => l && !l.startsWith("#"));
      const kept = [];
      for (let i = uriLines.length - 1; i >= 0; i--) {
        const rem = ownCounts.get(uriLines[i]) ?? 0;
        if (rem > 0) ownCounts.set(uriLines[i], rem - 1);
        else kept.push(uriLines[i]);
      }
      kept.reverse();
      url = whole(kept.find((l) => !/^file:/i.test(l)) ?? "");
    }
    const customTypes = [];
    for (const it of stringItems) if (typeof it.type === "string" && EARLY_CUSTOM_RE.test(it.type) && it.type.length <= 100 && !customTypes.includes(it.type)) customTypes.push(it.type);
    const winner = toks.find((t) => customTypes.includes(t)) ?? null;
    if (winner != null) {
      const val = dt?.getData?.(winner);
      if (typeof val !== "string" || val.length > 65536 || encoder.encode(val).length > 65536) {
        say?.("drop: custom drag data exceeds 65536 UTF-8 bytes");
      } else if (!earlyIsWellFormed(val)) {
        say?.("drop: custom drag data is not valid Unicode");
      } else if (!info.reject.includes(val)) {
        admittedCustom.push([0, winner, val]);
      }
    }
    const typeSet = new Set();
    const hasTextC = stringItems.some((i) => i.type === "text/plain") || (!stringItems.length && !fileItems.some((i) => i.type === "text/plain") && dtTypes.includes("text/plain"));
    const rawHasUrlC = stringItems.some((i) => i.type === "text/uri-list") || (!stringItems.length && !fileItems.some((i) => i.type === "text/uri-list") && dtTypes.includes("text/uri-list"));
    const liftOwnFiles = !fileItems.length && !dtFiles.length ? (allowFiles || allowUrl ? own : (lift?.filesMeta ?? [])) : [];
    const hasUrlC = lift && typeof lift.hasUrl === "boolean" && liftOwnFiles.length ? rawHasUrlC && lift.hasUrl : rawHasUrlC && (url !== "" || !liftOwnFiles.length);
    if (hasTextC) typeSet.add("text/plain");
    if (hasUrlC) typeSet.add("text/uri-list");
    for (const c of customTypes) typeSet.add(c);
    if (fileItems.length || dtFiles.length) {
      typeSet.add("files");
      const count = fileItems.length || dtFiles.length;
      for (let i = 0; i < count; i++) {
        if (earlyIsDir(fileItems[i])) continue;
        const m = earlyMime(dtFiles[i], fileItems[i]?.type);
        if (m && earlyIsOfferFileMime(m)) typeSet.add(m);
      }
    } else if (liftOwnFiles.length) {
      typeSet.add("files");
      for (const f of liftOwnFiles) {
        const m = earlyTrimLower(String(f.type || "").split(";")[0]);
        if (m && earlyIsOfferFileMime(m)) typeSet.add(m);
      }
    }
    dropTypes = [...typeSet].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
    if (allowFiles) {
      const fileToks = isOmitted ? ["files"] : toks.filter(earlyIsFileTok);
      filteredOwn = own.filter((f) => fileToks.some((tok) => earlyMatchesFileToken(tok, earlyTrimLower(String(f.type || "").split(";")[0]))));
      const count = fileItems.length || dtFiles.length;
      for (let i = 0; i < count; i++) {
        const item = fileItems[i], file = dtFiles[i];
        let entry = null;
        try { entry = item?.webkitGetAsEntry?.() ?? null; } catch {}
        if (entry?.isDirectory) {
          if (!allowDirs) continue;
        } else {
          const mime = earlyMime(file, item?.type);
          if (!fileToks.some((tok) => earlyMatchesFileToken(tok, mime))) continue;
        }
        handles.push(item?.getAsFileSystemHandle?.().catch(() => null) ?? null);
        entries.push(entry);
        files.push(file);
      }
    }
  } finally {
    info.retireLift?.();
  }
  const outcome = globalThis[LAST_DROP_OUTCOME];
  if (!files.length && !filteredOwn.length) {
    const any = Boolean(text || url || admittedCustom.length);
    if (any && live()) {
      e.exactDelivered = true;
      try {
        fire(38, `${at}\n${JSON.stringify([[], text, url, dropTypes, admittedCustom])}`);
      } catch (err) {
        e.exactDelivered = false;
        if (dt) dt.dropEffect = "none";
        if (lift) lift.refusedOnDrop = true;
        if (outcome) outcome.claimed = false;
        try { e.exactLeave?.(); } catch {}
        lift = null;
        throw err;
      }
      if (outcome) outcome.claimed = true;
      e.exactRelease?.();
      e.exactLands?.();
    } else {
      if (dt) dt.dropEffect = "none";
      if (lift) lift.refusedOnDrop = true;
      if (outcome) outcome.claimed = false;
      e.exactLeave?.();
      say?.(any ? "drop: refused: the node it dropped on is gone" : "drop: refused: nothing it carried arrived");
    }
    lift = null;
    return;
  }
  lift = null;
  const pendingVisit = e.exactWaits ? e.exactWaits() : live;
  const stillLive = () => live() && pendingVisit();
  const pending = Promise.resolve(glue()).then(async (m) => {
    if (!m) return [];
    const ready = await Promise.all(handles);
    if (!stillLive()) return [];
    if (filteredOwn.length) {
      const offered = await Promise.all(filteredOwn.map(async ({ href, name, type }) => {
        const r = await fetch(href);
        if (!r.ok) throw new Error(`${name}: ${r.status}`);
        return new File([await r.blob()], name, { type });
      }));
      return stillLive() ? m.dropped([], offered, [], stillLive) : [];
    }
    const kR = [], kF = [], kE = [];
    for (let i = 0; i < files.length; i++) {
      if (ready[i]?.kind === "directory" && !allowDirs) continue;
      kR.push(ready[i]); kF.push(files[i]); kE.push(entries[i]);
    }
    return kF.length && stillLive() ? m.dropped(kR, kF, kE, stillLive) : [];
  }).catch((err) => { if (stillLive()) say?.(`drop: its files could not be read: ${err?.message ?? err}`); return []; }).then((found) => {
    if (!stillLive()) { if (outcome) outcome.claimed = false; e.exactLeave?.(); return; }
    if (!found.length) say?.("drop: the browser handed over no file");
    if (found.length || text || url || admittedCustom.length) {
      e.exactDelivered = true;
      try {
        fire(38, `${at}\n${JSON.stringify([found, text, url, dropTypes, admittedCustom])}`);
      } catch (err) {
        e.exactDelivered = false;
        if (outcome) outcome.claimed = false;
        try { e.exactLeave?.(); } catch {}
        throw err;
      }
      if (outcome) outcome.claimed = true;
      e.exactLands?.();
    } else {
      if (outcome) outcome.claimed = false;
      e.exactLeave?.();
      say?.("drop: refused: nothing it carried arrived");
    }
  }).finally(() => { if (outcome) outcome.pending = null; });
  if (outcome) outcome.pending = pending;
  trackFn(pending);
  e.exactRelease?.();
}
const earlyStateOf = (doc) => (doc[EARLY_STATE] ??= { over: new Map(), waiting: new Map(), held: new Set(), heard: new Map(), hovering: new Set(), frame: 0, at: null, seen: 0, last: null, resume: null, owe: null });
const earlyDragBinding = (el) => el?.exactDrags ?? el?.exactEarlyDrags ?? null;
const earlyCanEnter = (el) => {
  const b = earlyDragBinding(el);
  return Boolean(b && el.isConnected !== false && !el.exactRetired && !el.closest?.("[data-exiting]") && b.allowed());
};
function earlyPointOf(ev) {
  return { clientX: ev.clientX, clientY: ev.clientY, shiftKey: Boolean(ev.shiftKey), ctrlKey: Boolean(ev.ctrlKey), altKey: Boolean(ev.altKey), metaKey: Boolean(ev.metaKey) };
}
function earlyTaken(el, point, types, answer = undefined) {
  const b = earlyDragBinding(el);
  const e = { ...point, ...(answer !== undefined ? { exactAnswer: answer } : {}), exactTypes: types ?? [] };
  e.exactLine = b?.capture?.(e);
  return e;
}
function earlyStopFrame(state) {
  if (state?.frame && typeof cancelAnimationFrame === "function") cancelAnimationFrame(state.frame);
  if (state) state.frame = 0;
}
function earlyCloseVisit(state, visit, e, leave, retiring = false) {
  const el = visit?.el;
  if (!el) return;
  visit.el = null;
  visit.claim = null;
  if (visit.leaveAt !== undefined && visit.leaveAt !== null) {
    const drops = state.waiting.get(el);
    if (drops) {
      drops.delete(visit);
      if (!drops.size) state.waiting.delete(el);
    }
    visit.leaveAt = null;
  } else if (visit.waitingEl) {
    const drops = state.waiting.get(visit.waitingEl);
    if (drops) {
      drops.delete(visit);
      if (!drops.size) state.waiting.delete(visit.waitingEl);
    }
    visit.waitingEl = null;
  }
  if (!visit.entered) return;
  const b = earlyDragBinding(el);
  const fire = leave && b?.kinds.get("dragleave");
  const connected = retiring && el.isConnected !== false;
  return () => {
    if (fire && (connected || el.isConnected !== false)) fire(e);
    else b?.retainLeave?.(false);
  };
}
const earlyHasDropAccept = (el) => (el.hasAttribute ? el.hasAttribute("data-dropaccept") === true : el.getAttribute?.("data-dropaccept") != null);
function earlyCrossings(state, target, evalResult, types, point) {
  const was = state.over;
  const now = new Map();
  const hit = target?.nodeType === 3 ? target.parentElement : target;
  for (let el = hit; el; el = el.parentNode) {
    if (!earlyCanEnter(el)) continue;
    if (earlyHasDropAccept(el) && !(evalResult.verdict === "copy" && evalResult.owner === el)) continue;
    const visit = was.get(el) ?? { el, entered: false, types };
    visit.types = types;
    now.set(el, visit);
  }
  state.over = now;
  const records = [];
  for (const [el, visit] of now) {
    if (was.has(el)) continue;
    state.heard.delete(el);
    if (state.waiting.has(el)) state.held.add(el);
    else records.push(["dragenter", visit, earlyTaken(el, point, visit.types)]);
  }
  for (const [el, visit] of was) {
    if (now.has(el)) continue;
    state.heard.delete(el);
    const leaveTypes = types ?? visit.types;
    visit.types = leaveTypes;
    if (!state.held.delete(el)) records.push(["dragleave", visit, el.isConnected !== false ? earlyTaken(el, point, leaveTypes) : null]);
  }
  return records;
}
function earlyHear(state, records) {
  let ranAny = false, threw = false, firstErr;
  for (const [kind, visit, e] of records) {
    const el = visit.el;
    if (!el) continue;
    try {
      if (kind === "dragleave") {
        const end = earlyCloseVisit(state, visit, e, true);
        if (end) { end(); ranAny = true; }
      } else if (earlyCanEnter(el)) {
        const b = earlyDragBinding(el);
        visit.entered = true; b?.retainLeave?.(true); b?.kinds.get("dragenter")?.(e);
        ranAny = true;
      } else if (state.over.get(el) === visit) state.over.delete(el);
    } catch (err) { if (!threw) { threw = true; firstErr = err; } }
  }
  if (threw) throw firstErr;
  return ranAny;
}
function earlySyncOver(state, target, evalResult, types, point) { return earlyHear(state, earlyCrossings(state, target, evalResult, types, point)); }
function earlyClearOver(state, point, leave = true) {
  earlyStopFrame(state);
  const was = state.over; state.over = new Map(); state.heard.clear(); state.last = null;
  if (!was.size) return;
  const ends = [];
  for (const [el, visit] of was) {
    if (state.held.delete(el)) continue;
    ends.push(earlyCloseVisit(state, visit, el.isConnected !== false && point ? earlyTaken(el, point, visit.types) : null, leave));
  }
  let threw = false, firstErr;
  for (const end of ends) { try { end?.(); } catch (err) { if (!threw) { threw = true; firstErr = err; } } }
  if (threw) throw firstErr;
}
function earlyBuildOffer({ fileItems, dtFiles, ownFilesMeta, types, hasText, hasUrl, customTypes, offerTypes, copyAllowed, lift, probeFiles = null }) {
  const items = [];
  if (fileItems.length) {
    for (let i = 0; i < fileItems.length; i++) {
      const probeMeta = Array.isArray(probeFiles) ? probeFiles[i] : null;
      const isDir = probeMeta ? Boolean(probeMeta.isDirectory) : earlyIsDir(fileItems[i]);
      const rawType = isDir
        ? ""
        : probeMeta
          ? (probeMeta.unknown ? "" : earlyTrimLower(String(probeMeta.mime || "").split(";")[0]))
          : (dtFiles[i] ? earlyMime(dtFiles[i]) : earlyTrimLower(String(fileItems[i].type || "").split(";")[0]));
      items.push({ has_text: false, has_url: false, has_file: true, file_mimes: rawType ? [rawType] : [], unknown_file_type: !isDir && (probeMeta?.unknown ? true : !rawType), provisional_uri_list: false, provisional_text_link: false, custom_types: [], local_custom_data: null });
    }
  } else if (types.includes("Files")) {
    if (dtFiles.length) {
      for (const f of dtFiles) {
        const rawType = earlyMime(f);
        items.push({ has_text: false, has_url: false, has_file: true, file_mimes: rawType ? [rawType] : [], unknown_file_type: !rawType, provisional_uri_list: false, provisional_text_link: false, custom_types: [], local_custom_data: null });
      }
    } else {
      items.push({ has_text: false, has_url: false, has_file: true, file_mimes: [], unknown_file_type: true, provisional_uri_list: false, provisional_text_link: false, custom_types: [], local_custom_data: null });
    }
  } else if (ownFilesMeta.length) {
    for (const f of ownFilesMeta) {
      const rawType = earlyTrimLower(String(f.type || "").split(";")[0]);
      items.push({ has_text: false, has_url: false, has_file: true, file_mimes: rawType ? [rawType] : [], unknown_file_type: !rawType, provisional_uri_list: false, provisional_text_link: false, custom_types: [], local_custom_data: null });
    }
  }
  if (hasText || hasUrl || customTypes.length) {
    const localCustomData = lift && lift.customType != null && lift.customData != null && customTypes.includes(lift.customType) ? [lift.customType, lift.customData] : null;
    items.push({ has_text: hasText, has_url: hasUrl, has_file: false, file_mimes: [], unknown_file_type: false, provisional_uri_list: false, provisional_text_link: false, custom_types: customTypes, local_custom_data: localCustomData });
  }
  return { items, types: offerTypes, copy: copyAllowed, liftRef: lift ? new WeakRef(lift) : null, localProvenance: Boolean(lift), dataTransfer: null };
}
function guardEarlyRefusal(doc) {
  if (!doc || typeof doc.addEventListener !== "function" || doc[Symbol.for("exact.fullDropTracked")] || doc[Symbol.for("exact.preGlueDropGuard")] || doc[PRE_INPUT_GUARD]) return;
  const state = earlyStateOf(doc);
  earlyStopFrame(state);
  globalThis[RETIRE_EARLY] = (el) => {
    const visit = state.over.get(el);
    state.over.delete(el);
    state.held.delete(el);
    state.heard.delete(el);
    for (const drop of [...(state.waiting.get(el) ?? [])]) {
      const end = earlyCloseVisit(state, drop, drop.leaveAt, !drop.claim?.exactDelivered, true);
      if (end) queueMicrotask(end);
    }
    if (visit) {
      const point = state.at ?? state.last?.at ?? null;
      const end = earlyCloseVisit(state, visit, visit.entered && point ? earlyTaken(el, point, visit.types) : null, true, true);
      if (end) queueMicrotask(end);
    }
  };
  const ac = new AbortController();
  doc[PRE_INPUT_GUARD] = ac;
  const evalOfferAt = (target, offer, isDrop, dt) => {
    const t = target?.nodeType === 3 ? target.parentElement : target;
    const f = earlyEditableFieldAt(t);
    const items = offer?.items ?? [];
    const hasExactItems = items.length > 0;
    const copyAllowed = Boolean(offer?.copy);
    const lift = offer?.liftRef?.deref() ?? null;
    const hasFiles = items.some((it) => it.has_file || it.unknown_file_type);
    const hasText = items.some((it) => it.has_text);
    const hasUrl = items.some((it) => it.has_url);
    const customTypes = [];
    for (const it of items) for (const c of it.custom_types ?? []) if (!customTypes.includes(c)) customTypes.push(c);
    const invalidByType = new Map();
    for (let el = t; el; el = el.parentNode) {
      if (!el.exactDrop || !el.isConnected || !el.exactDrop.allowed() || el.closest?.("[data-exiting]")) continue;
      const rule = earlyParseAccept(el);
      const isOmitted = rule.kind === "omitted";
      const toks = rule.tokens;
      const acceptsAnyFile = isOmitted || toks.includes("files");
      const fileToks = isOmitted ? ["files"] : toks.filter(earlyIsFileTok);
      const fileClaim = hasFiles && fileToks.length > 0 && (acceptsAnyFile || items.some((it) => {
        if (!it.has_file && !it.unknown_file_type) return false;
        if (it.unknown_file_type) return true;
        return (it.file_mimes ?? []).some((m) => fileToks.some((tok) => earlyMatchesFileToken(tok, m)));
      }));
      const winner = toks.find((p) => customTypes.includes(p)) ?? null;
      const reject = winner != null ? earlyRejectSet(el) : [];
      const customVal = isDrop && winner != null ? dt?.getData?.(winner) : null;
      const customErr = isDrop && winner != null
        ? (typeof customVal !== "string" || customVal.length > 65536 || encoder.encode(customVal).length > 65536
          ? "drop: custom drag data exceeds 65536 UTF-8 bytes"
          : !earlyIsWellFormed(customVal) ? "drop: custom drag data is not valid Unicode" : null)
        : null;
      const customValid = customErr == null;
      const customNotRejected = isDrop
        ? (customValid && !reject.includes(customVal))
        : !(lift && lift.customType === winner && lift.customData != null && reject.includes(lift.customData));
      const customFieldClaim = winner != null && customNotRejected;
      const customAccepts = winner != null && (isDrop ? (!customValid || !reject.includes(customVal)) : customNotRejected);
      let provisionalFieldClaim = false;
      if (f && f !== el && el.contains?.(f)) {
        if (!hasExactItems) continue;
        if (isOmitted) {
          if (!hasFiles && hasText) continue;
        } else if (hasText) {
          if (!fileClaim && !customFieldClaim) {
            if (customErr && !invalidByType.has(winner)) invalidByType.set(winner, customErr);
            continue;
          }
          const definitiveLocalFile = Boolean(offer?.localProvenance && items.some((it) =>
            it.has_file && !it.unknown_file_type && (it.file_mimes ?? []).some((m) => Boolean(m) && fileToks.some((tok) => earlyMatchesFileToken(tok, m)))
          ));
          const definitiveLocalCustom = Boolean(offer?.localProvenance && lift && winner != null && lift.customType === winner && lift.customData != null && customFieldClaim);
          if (!isDrop && !(acceptsAnyFile && hasFiles) && !definitiveLocalFile && !definitiveLocalCustom) provisionalFieldClaim = true;
        }
      }
      const accepts = hasExactItems && rule.kind !== "none" && (isOmitted
        ? (hasFiles || hasText || hasUrl)
        : (fileClaim || (hasText && toks.includes("text/plain")) || (hasUrl && toks.includes("text/uri-list")) || customAccepts));
      const isSelfHover = Boolean(offer?.localProvenance && earlyIsSameLiftSource(lift, el));
      const verdict = copyAllowed && accepts ? "copy" : (isSelfHover ? "cancel" : "forbidden");
      if (verdict === "copy" && winner != null) invalidByType.delete(winner);
      return {
        owner: el,
        verdict,
        rule,
        reject,
        provisionalFieldClaim: verdict === "copy" && provisionalFieldClaim,
        isSelfHover,
        invalidCustomErrors: [...new Set(invalidByType.values())],
      };
    }
    return { owner: null, verdict: "cancel", rule: null, reject: [], provisionalFieldClaim: false, isSelfHover: false, invalidCustomErrors: [...new Set(invalidByType.values())] };
  };
  const earlyLook = () => {
    state.frame = 0;
    const last = state.last;
    if (!last?.at || !last.offer || !(state.over.size || last)) return;
    const point = last.at;
    if (last.ref && !last.ref.deref()?.isConnected && performance.now() - (state.seen ?? 0) > 1000) {
      earlyClearOver(state, point, true);
      return;
    }
    const hit = typeof doc.elementFromPoint === "function" ? doc.elementFromPoint(point.clientX, point.clientY) : last.ref?.deref();
    const res = hit ? evalOfferAt(hit, last.offer, false, null) : { owner: null, verdict: "cancel", rule: null, reject: [] };
    const taker = res.verdict === "copy" ? res.owner : null;
    const types = last.offer.types ?? [];
    const crossed = earlyCrossings(state, hit, res, types, point);
    const records = [...state.over.keys()].filter((el) => !state.held.has(el) && earlyDragBinding(el)?.kinds.has("dragover")).map((el) => {
      const e = earlyTaken(el, point, types, taker === el ? "copy" : "none");
      return [el, e, JSON.stringify([e.exactLine, e.clientX, e.clientY, e.shiftKey, e.ctrlKey, e.altKey, e.metaKey, e.exactAnswer, e.exactTypes])];
    });
    earlyHear(state, crossed);
    for (const [el, e, record] of records) {
      if (!state.over.has(el) || state.held.has(el) || !earlyCanEnter(el) || state.heard.get(el) === record) continue;
      state.heard.set(el, record);
      earlyDragBinding(el)?.kinds.get("dragover")?.(e);
    }
    earlyOwe();
  };
  const earlyOwe = (force = false) => {
    if (state.frame || typeof requestAnimationFrame !== "function" || !(state.over.size || state.last)) return;
    let needs = force;
    if (!needs && state.hovering) {
      for (const ref of state.hovering) {
        const el = ref.deref();
        if (!el) state.hovering.delete(ref);
        else if (el.isConnected !== false) { needs = true; break; }
      }
    }
    if (!needs) {
      for (const el of state.over.keys()) {
        if (earlyDragBinding(el)?.kinds.has("dragover")) { needs = true; break; }
      }
    }
    if (!needs && doc.querySelector?.('[data-dropaccept],[data-dropreject],[data-springload]:not([data-springload="false"])')) {
      needs = true;
    }
    if (needs) state.frame = requestAnimationFrame(earlyLook);
  };
  state.owe = earlyOwe;
  const resumeLocal = (fallbackPoint = null) => {
    const last = state.last;
    const point = last?.at ?? fallbackPoint;
    let owed = [];
    if (state.over.size && point) {
      const hit = typeof doc.elementFromPoint === "function" ? doc.elementFromPoint(point.clientX, point.clientY) : last?.ref?.deref();
      const res = hit && last?.offer ? evalOfferAt(hit, last.offer, false, null) : { owner: null, verdict: "cancel", rule: null, reject: [] };
      owed = earlyCrossings(state, hit, res, last?.offer?.types ?? null, point);
    }
    for (const [el, visit] of [...state.over]) {
      if (state.waiting.has(el) || !state.held.delete(el)) continue;
      if (earlyCanEnter(el) && (!earlyHasDropAccept(el) || last?.offer)) {
        owed.push(["dragenter", visit, point ? earlyTaken(el, point, visit.types) : { exactTypes: visit.types }]);
      } else state.over.delete(el);
    }
    earlyHear(state, owed);
    earlyOwe();
  };
  state.resume = resumeLocal;
  const handle = (ev) => {
    const isDrop = ev.type === "drop";
    if (isDrop && ev.exactProbe) return;
    const dt = ev.dataTransfer;
    const types = [...(dt?.types ?? [])];
    const items = dt?.items ? [...dt.items] : [];
    if (!types.length && !items.length) return;
    const point = earlyPointOf(ev);
    let lift = earlyVerifiedLift(ev, dt);
    const fileItems = items.filter((i) => i?.kind === "file");
    const stringItems = items.filter((i) => i?.kind === "string");
    const dtFiles = dt?.files ? [...dt.files] : [];
    const ownFilesMeta = !fileItems.length && !types.includes("Files") && lift?.filesMeta?.length ? lift.filesMeta : [];
    const hasFiles = fileItems.length > 0 || types.includes("Files") || ownFilesMeta.length > 0;
    const hasText = stringItems.some((i) => i.type === "text/plain") || (!stringItems.length && !fileItems.some((i) => i.type === "text/plain") && types.includes("text/plain"));
    const rawHasUrl = stringItems.some((i) => i.type === "text/uri-list") || (!stringItems.length && !fileItems.some((i) => i.type === "text/uri-list") && types.includes("text/uri-list"));
    const hasUrl = rawHasUrl && !(ownFilesMeta.length && !lift.hasUrl);
    const customTypes = [];
    for (const i of stringItems) if (typeof i.type === "string" && EARLY_CUSTOM_RE.test(i.type) && i.type.length <= 100 && !customTypes.includes(i.type)) customTypes.push(i.type);
    const hasExactItems = hasFiles || hasText || hasUrl || customTypes.length > 0;
    const offerTypeSet = new Set();
    if (hasText) offerTypeSet.add("text/plain");
    if (hasUrl) offerTypeSet.add("text/uri-list");
    for (const c of customTypes) offerTypeSet.add(c);
    if (hasFiles) {
      offerTypeSet.add("files");
      if (ownFilesMeta.length) {
        for (const of of ownFilesMeta) {
          const m = earlyTrimLower(String(of.type || "").split(";")[0]);
          if (m && earlyIsOfferFileMime(m)) offerTypeSet.add(m);
        }
      } else {
        const count = fileItems.length || dtFiles.length;
        for (let i = 0; i < count; i++) {
          if (earlyIsDir(fileItems[i])) continue;
          const m = earlyMime(dtFiles[i], fileItems[i]?.type);
          if (m && earlyIsOfferFileMime(m)) offerTypeSet.add(m);
        }
      }
    }
    const offerTypes = [...offerTypeSet].sort((a, b) => (a < b ? -1 : a > b ? 1 : 0));
    const copyAllowed = Boolean(ev.exactProbe) || EARLY_COPY_ALLOWED.has(dt?.effectAllowed ?? "uninitialized");
    const t = ev.target?.nodeType === 3 ? ev.target.parentElement : ev.target;
    const probeFiles = ev.exactProbe && Array.isArray(ev.exactProbeFiles) ? ev.exactProbeFiles : null;
    const curOffer = earlyBuildOffer({ fileItems, dtFiles, ownFilesMeta, types, hasText, hasUrl, customTypes, offerTypes, copyAllowed, lift, probeFiles });
    const res = evalOfferAt(t, curOffer, isDrop, isDrop ? dt : null);
    if (!isDrop) {
      if (!hasExactItems) {
        if (res.verdict === "forbidden") {
          ev.preventDefault?.();
          if (dt) dt.dropEffect = "none";
          if (ev.type === "dragover" && !ev.exactProbe) globalThis[LAST_DROP_OUTCOME] = { hoverVerdict: "forbidden", dropped: false, claimed: false, tracked: true, pending: null };
        }
        return;
      }
      const applyEarly = (r) => {
        if (ev.exactProbe) {
          ev.exactProbeVerdict = r.verdict;
          ev.exactProbeField = Boolean(earlyEditableFieldAt(t));
        }
        if (r.verdict === "copy") {
          if (!r.provisionalFieldClaim || ev.exactProbe) { ev.preventDefault?.(); if (dt) dt.dropEffect = "copy"; }
        } else if (r.verdict === "forbidden") {
          ev.preventDefault?.();
          if (dt) dt.dropEffect = "none";
        }
      };
      if (ev.exactProbe) { applyEarly(res); return; }
      state.at = point;
      state.seen = performance.now();
      state.last = { ref: ev.target ? new WeakRef(ev.target) : null, at: point, offer: curOffer };
      const enteredAny = earlySyncOver(state, t, res, offerTypes, point);
      const finalRes = enteredAny ? evalOfferAt(t, curOffer, false, null) : res;
      applyEarly(finalRes);
      if (ev.type === "dragover") globalThis[LAST_DROP_OUTCOME] = { hoverVerdict: finalRes.verdict, dropped: false, claimed: false, tracked: true, pending: null };
      earlyOwe();
      return;
    }
    if (res.invalidCustomErrors?.length) for (const err of res.invalidCustomErrors) log(err);
    earlyStopFrame(state);
    state.at = point;
    state.seen = performance.now();
    if (!hasExactItems) {
      if (res.verdict === "forbidden") {
        globalThis[LAST_DROP_OUTCOME] = { hoverVerdict: "forbidden", dropped: true, claimed: false, tracked: true, pending: null };
        ev.preventDefault?.();
        if (dt) dt.dropEffect = "none";
        if (lift) { lift.refusedOnDrop = true; earlyEndLift(lift); lift = null; }
        ev.stopPropagation?.();
        earlyClearOver(state, point, true);
      } else if (lift) {
        earlyEndLift(lift); lift = null;
      }
      return;
    }
    const taker = res.verdict === "copy" ? res.owner : null;
    const takerLine = taker ? earlyDragLine(taker, ev) : null;
    if (res.verdict === "forbidden") {
      ev.preventDefault?.();
      if (dt) dt.dropEffect = "none";
      if (lift) lift.refusedOnDrop = true;
      ev.stopPropagation?.();
    } else if (res.verdict === "cancel" && res.owner && res.isSelfHover && lift) {
      lift.refusedOnDrop = true;
    }
    const rawRecords = earlyCrossings(state, t, res, offerTypes, point);
    const nativeFieldKeeps = !taker && res.verdict === "cancel" && Boolean(earlyEditableFieldAt(t)) && hasText;
    globalThis[LAST_DROP_OUTCOME] = { hoverVerdict: res.verdict, dropped: true, claimed: nativeFieldKeeps, tracked: true, pending: null };
    const records = [], deferredLeaves = [];
    for (const rec of rawRecords) {
      const el = rec[1]?.el;
      if (
        rec[0] === "dragleave"
        && el
        && (
          (taker && el !== taker && (el.contains?.(taker) || el.contains?.(ev.target) || (taker.contains?.(el) && !earlyCanEnter(el))))
          || (nativeFieldKeeps && el.contains?.(ev.target))
        )
      ) {
        deferredLeaves.push(rec);
      } else {
        records.push(rec);
      }
    }
    for (const [el, visit] of [...state.over]) {
      if (state.held.delete(el)) {
        if (earlyCanEnter(el)) records.push(["dragenter", visit, earlyTaken(el, point, visit.types)]);
        else state.over.delete(el);
      }
    }
    let pending = [...state.over.values()];
    for (const visit of pending) {
      const el = visit.el;
      let drops = state.waiting.get(el);
      if (!drops) state.waiting.set(el, drops = new Set());
      drops.add(visit);
      visit.waitingEl = el;
      if (el === taker) visit.claim = ev;
      visit.leaveAt = el.isConnected !== false ? earlyTaken(el, point, visit.types) : null;
      state.heard.delete(el);
    }
    for (const [, visit, leaveAt] of deferredLeaves) {
      const el = visit.el;
      let drops = state.waiting.get(el);
      if (!drops) state.waiting.set(el, drops = new Set());
      drops.add(visit);
      visit.waitingEl = el;
      visit.leaveAt = leaveAt;
      pending.push(visit);
    }
    state.over = new Map();
    state.last = null;
    let waits = false;
    const finish = (visits, leave) => {
      const ends = visits.map((visit) => earlyCloseVisit(state, visit, visit.leaveAt, leave));
      let threw = false, firstErr;
      for (const end of ends) { try { end?.(); } catch (err) { if (!threw) { threw = true; firstErr = err; } } }
      return threw ? { firstErr } : null;
    };
    const settle = (leave) => {
      if (!pending) return;
      const all = pending;
      pending = null;
      if (!all.length || all.some((v) => v.el)) {
        const failed = finish(all, leave);
        state.resume?.(point);
        if (failed) throw failed.firstErr;
      }
    };
    ev.exactRelease = () => {
      if (!pending) return;
      const others = pending.filter((visit) => visit.el && visit.el !== taker);
      if (!others.length) return;
      pending = pending.filter((visit) => visit.el === taker);
      const leaving = others.map((visit) => visit.el);
      const failed = finish(others, true);
      if (leaving.some((el) => state.held.has(el) && !state.waiting.has(el))) state.resume?.(point);
      if (failed) throw failed.firstErr;
    };
    ev.exactLeave = () => settle(true);
    ev.exactWaits = () => {
      waits = true;
      return () => pending !== null && Boolean(taker && taker.isConnected !== false && !taker.exactRetired && !taker.closest?.("[data-exiting]"));
    };
    ev.exactLands = () => settle(false);
    const refused = res.verdict === "forbidden" || (res.verdict === "cancel" && res.owner && res.isSelfHover);
    const info = refused ? null : { el: taker, line: takerLine, rule: res.rule, reject: res.reject, lift, retireLift: null };
    if (info) {
      info.retireLift = () => { const l = lift; lift = null; info.lift = null; if (l) earlyEndLift(l); };
      if (taker) ev.exactEarlyDrop = info;
    }
    let hearThrew = false, hearErr;
    try { earlyHear(state, records); } catch (err) { hearThrew = true; hearErr = err; }
    if (refused) {
      if (lift) { earlyEndLift(lift); lift = null; }
      try { settle(true); } catch (err) { if (!hearThrew) { hearThrew = true; hearErr = err; } }
    } else {
      setTimeout(() => { info.retireLift(); if (!ev.exactTaken) ev.exactLeave(); else if (!waits) settle(false); });
    }
    if (hearThrew) throw hearErr;
  };
  for (const type of ["dragenter", "dragover", "drop"]) doc.addEventListener(type, handle, { capture: true, signal: ac.signal });
  doc.addEventListener("dragleave", (ev) => {
    const last = state.last;
    if (!last?.ref || ev.target !== last.ref.deref()) return;
    earlyClearOver(state, earlyPointOf(ev), true);
  }, { capture: true, signal: ac.signal });
  doc.addEventListener("dragend", () => earlyClearOver(state, state.last?.at ?? null, true), { capture: true, signal: ac.signal });
}

export function setInputReady(ready) {
  host.inputReady = ready;
  root.setAttribute("aria-busy", String(!ready));
  if (ready) {
    for (const el of views.values()) {
      if (authoredDisabled.has(el)) {
        el.disabled = authoredDisabled.get(el);
        authoredDisabled.delete(el);
      }
    }
  }
  if (ready) {
    motion.commit();
    focusAutofocus();
    notifyKeyboardGeometry();
  }
}
function ensureMessageListener() {
  if (host.messageListening) {
    return;
  }
  host.messageListening = true;
  window.addEventListener("message", (event) => {
    for (const el of messageFrames) {
      if (event.source !== el.contentWindow) {
        continue;
      }
      if (!guestMessageAuthorized(el, event.origin)) {
        return;
      }
      let payload = event.data;
      if (typeof payload !== "string") {
        try {
          payload = JSON.stringify(payload);
        } catch {
          return;
        }
      }
      if (typeof payload !== "string") {
        return;
      }
      const id = Number(el.dataset.view);
      const go = () => {
        if (views.get(id) === el && !retiredViews.has(el) && messageFrames.has(el) && guestMessageAuthorized(el, event.origin)) {
          send(host.wasm.exact_dispatch(id, 9, writeIn(payload), now()));
        }
      };
      if (host.inputReady) {
        go();
      } else {
        moduleReady.then(() => host.inputReady && go());
      }
      return;
    }
  });
}
/** The first root hears a key and the clipboard with nothing focused (`atBody`), so the stop `attach` gave it for those
 * alone goes: as a stop it would take the focus at every click on the page's text (src/element_semantic.rs `tab_stop`).
 * A root that is no longer the first has its stop again. */
export function rootStop(el, first) {
  if (!el.exactBodyStop || el.exactAuthoredTabIndex != null) return;
  if (first) el.removeAttribute("tabindex");
  else el.tabIndex = 0;
}
export function attach(el, id, handlers) {
  el.dataset.view = String(id);
  el.exactHandlers = handlers;
  if (handlers.length) {
    el.dataset.exactOn = handlers.join(" ");
  } else {
    delete el.dataset.exactOn;
  }
  el.exactFlowEvents = [...new Set(handlers.flatMap((k) => ({
    press: ["click"],
    hover: ["pointerenter", "pointerleave"],
    focus: ["focus"],
    blur: ["blur"],
    focusin: ["focusin"],
    focusout: ["focusout"],
    key: ["keydown"],
    keycapture: ["keydown"],
    keyup: ["keyup"]
  })[k] ?? []))];
  if (el.exactMedia) {
    el.exactMedia.handlers = handlers;
  }
  if (handlers.includes("message")) {
    messageViews.add(id);
  }
  const on = (event, handle, capture = false) => {
    const heard = (e) => {
      if ((views.get(id) === el && !retiredViews.has(el) || event === "focusout" && focus.detached(el, e)) && (host.inputReady || event === "load" || event === "error" && el instanceof HTMLIFrameElement) && !(host.page?.restoringFocus && [
        "focus",
        "blur",
        "focusin",
        "focusout"
      ].includes(event))) {
        handle(e);
      }
    };
    el.addEventListener(event, heard, capture);
    return heard;
  }, atBody = (kind, heard) => {
    (el.exactBody ??= {})[kind] = heard;
    host.bodyHeard ??= [
      "keydown",
      "keyup",
      "copy",
      "cut",
      "paste"
    ].map((t) => document.documentElement.addEventListener(t, (e) => {
      const h = root.firstElementChild?.exactBody;
      if (!h || e.target !== document.body && e.target !== document.documentElement) {
        return;
      }
      if (t === "keydown") {
        h.keycapture?.(e);
        h.key?.(e);
      } else {
        h[t]?.(e);
      }
    }));
  };
  // with nothing focused a key or a clipboard event targets `<body>`, outside the app, where the DOM's `window` listeners hear it: the first root's handlers hear any event whose target is `<body>` or `<html>` (never a node a flow forwards a copy to, detached), on `<html>` as it bubbles, so after the shortcuts and before the document's defaults, its `keycapture` before its `key` (rt.js `atBody`)
  if (el instanceof HTMLInputElement || el instanceof HTMLTextAreaElement) {
    on("compositionstart", () => {
      clearTimeout(compositionFlush.get(el));
      composing.add(el);
    });
    on("compositionend", () => {
      compositionFlush.set(el, setTimeout(() => {
        composing.delete(el);
        if (views.get(id) !== el || retiredViews.has(el)) {
          return;
        }
        if (heldValues.has(el)) {
          writeValue(el, ...heldValues.get(el));
        }
        markupPending.delete(el);
        syncMarkup(el);
      }, 0));
    });
  }
  if (el.localName === "img" && (handlers.includes("load") || handlers.includes("error"))) {
    imageEvents(el, (failure) => {
      // kind 8, or a media `error` (kind 19) with its message
      const go = () => {
        if (views.get(id) === el && !retiredViews.has(el) && handlers.includes(failure == null ? "load" : "error")) {
          send(failure == null ? host.wasm.exact_dispatch(id, 8, 0, now()) : host.wasm.exact_dispatch(id, 19, writeIn("error\n" + failure), now()));
        }
      };
      if (host.inputReady) {
        go();
      } else {
        moduleReady.then(() => host.inputReady && go());
      }
      // an image that lands before the data executor is heard once it is
    });
  }
  if (el instanceof HTMLIFrameElement) {
    if (!iframeLoading.has(el)) {
      iframeLoading.set(el, true);
    }
    const arrived = (failure) => {
      iframeLoading.set(el, false);
      const source = el.exactAppFrame, go = () => {
        if (views.get(id) === el && !retiredViews.has(el) && el.exactAppFrame === source && handlers.includes(failure == null ? "load" : "error")) {
          send(failure == null ? host.wasm.exact_dispatch(id, 8, 0, now()) : host.wasm.exact_dispatch(id, 19, writeIn("error\n" + failure), now()));
        }
      };
      if (host.inputReady) {
        go();
      } else {
        moduleReady.then(() => host.inputReady && go());
      }
    };
    on("error", (ev) => arrived(ev.detail ?? "iframe did not load"));
    on("load", () => {
      if (el.exactAppFrame && !el.exactAppFrame.url) {
        return;
      }
      arrived(null);
    });
    if (handlers.includes("capture")) {
      on("exactcapture", (ev) => {
        if (views.get(id) === el && !retiredViews.has(el)) {
          send(host.wasm.exact_dispatch(id, 58, writeIn("capture\n" + JSON.stringify(ev.detail)), now()));
        }
      });
    }
    /* a capture's refusal (LLP 1020.002 D7) */
    if (handlers.some((h) => /^(navigate|currententrychange|navigatesuccess|navigateerror)$/.test(h))) {
      frameNav().then((m) => m.watch(el, (name, r) => {
        const go = () => {
          if (views.get(id) === el && !retiredViews.has(el) && handlers.includes(name)) {
            send(host.wasm.exact_dispatch(id, 58, writeIn(name + "\n" + JSON.stringify(r)), now()));
          }
        };
        if (host.inputReady) {
          go();
        } else {
          moduleReady.then(() => host.inputReady && go());
        }
      }));
    }
    // a same-origin guest's navigation records, kind 58 (frame-navigation.js)
    if (handlers.includes("message")) {
      messageFrames.add(el);
      ensureMessageListener();
    }
  }
  // element hears these.
  // A pressable takes the focus too, as natively (chat F14); input-glue.js activates it by key.
  if (handlers.some((k) => [
    "focus",
    "blur",
    "key",
    "keyup",
    "press",
    "copy",
    "cut",
    "paste"
  ].includes(k)) && !el.matches("input, button, select, textarea, a[href], summary") && !el.exactMarkup && !el.hasAttribute("tabindex")) {
    el.tabIndex = 0;
    // a stop for a key or the clipboard alone, which `rootStop` takes from the first root
    el.exactBodyStop = !handlers.some((k) => ["focus", "blur", "press"].includes(k));
  }
  for (const kind of handlers) {
    if (kind === "press") {
      // A link inside a pressable node is the innermost activation, as a
      // nested press is: the link navigates and the outer press stays out.
      on("click", (e) => {
        const a = e.target.closest?.("a[href]");
        if (a && a !== el && el.contains(a)) {
          return;
        }
        for (let n = e.target; n && n !== el.parentNode; n = n.parentNode) {
          if (n.nodeType === 1 && n.hasAttribute("disabled")) {
            e.stopPropagation();
            return;
          }
        }
        focus.press(e, el, () => send(host.wasm.exact_dispatch(id, 0, writeIn(`${e.clientX},${e.clientY},` + (e.shiftKey ? "Shift+" : "") + (e.ctrlKey ? "Control+" : "") + (e.altKey ? "Alt+" : "") + (e.metaKey ? "Meta+" : "")), now())));
      });
    } else if (kind === "pan") {
      let pan;
      on("pointerdown", (e) => (pan ??= host.inputHandlers?.pan(el, id, on))?.(e));
      el.exactPanRetire = () => pan?.retire?.();
    } else if (kind === "scroll") {
      // The offsets, then the extents an action's `ScrollEvent` reads (chat F4).
      const sendScroll = () => {
        const port = scrollPort(el);
        const n = writeIn(`${port.scrollLeft},${port.scrollTop},${port.scrollWidth},${port.scrollHeight},${port.clientWidth},${port.clientHeight}`);
        send(host.wasm.exact_dispatch(id, 13, n, now()));
      };
      on("scroll", () => { if (!pageScroller(el)) sendScroll(); });
      (el.exactDocScroll ??= new Set()).add(() => {
        if (views.get(id) === el && !retiredViews.has(el) && host.inputReady) sendScroll();
      });
    } else if (kind === "swiperight" || kind === "swipeleft") {
      // one recognizer for either or both ways (motion-glue.js)
      if (!el.exactSwipe) {
        el.exactSwipe = true;
        motion.attachSwipe(el, id, on);
      }
    } else if (kind === "scrolldragstart" || kind === "scrolldragend") {
      if (!el.exactScrollDrag) {
        el.exactScrollDrag = true;
        const wants = (k) => el.exactHandlers.includes(k);
        const onDoc = scrollDrag(
          el,
          on,
          () => wants("scrolldragstart") && send(host.wasm.exact_dispatch(id, 62, 0, now())),
          (vx, vy) => wants("scrolldragend") && send(host.wasm.exact_dispatch(id, 63, writeIn(`${vx},${vy}`), now())),
        );
        (el.exactDocScroll ??= new Set()).add(() => {
          if (views.get(id) === el && !retiredViews.has(el) && host.inputReady) onDoc();
        });
      }
    } else if (kind === "heightrelease") {
      motion.attachHeightDrag(el, id, on);
    } else if (kind === "transformrelease") {
      motion.attachTransformDrag(el, id, on);
    } else if (kind === "resize") {
      let landed;
      const first = new Promise((r) => {
        landed = r;
      });
      host.mediaAttaching.add(first);
      host.sizes.add(first);
      first.finally(() => {
        host.mediaAttaching.delete(first);
        host.sizes.delete(first);
      });
      el.exactResize = landed;
      (loadOnce(host, "resizes", () => Promise.all([loadAfterPaint("./resize-glue.js", "observeResize"), host.geometryLoading?.catch(() => {})]).then(([o]) => o))).then((observe) => {
        observe(el, (r) => {
          try {
            if (views.get(id) === el && !retiredViews.has(el)) {
              send(host.wasm.exact_dispatch(id, 39, writeIn(`${r.x},${r.y},${r.width},${r.height}`), now()));
            }
          } finally {
            landed();
          }
        });
        if (!el.isConnected || !el.getClientRects().length) {
          landed();
        } else {
          const bound = setTimeout(landed, globalThis.__exactFirstSizeBound ?? 2e3);
          first.then(() => clearTimeout(bound));
        }
      }).catch((e) => {
        log(`resize: ${e.message}`);
        landed();
      });
    } else if (kind === "intersect") {
      let landed;
      const first = new Promise((r) => {
        landed = r;
      });
      host.mediaAttaching.add(first);
      host.sizes.add(first);
      first.finally(() => {
        host.mediaAttaching.delete(first);
        host.sizes.delete(first);
      });
      el.exactIntersect = landed;
      // (a view retired before it is observed lets go at once)
      (loadOnce(host, "intersects", () => loadAfterPaint("./intersect-glue.js", "observeIntersect"))).then((observe) => {
        if (views.get(id) !== el || retiredViews.has(el)) {
          landed();
          return;
        }
        const stop = observe(el, (r) => {
          try {
            if (views.get(id) === el && !retiredViews.has(el)) {
              send(host.wasm.exact_dispatch(id, 45, writeIn(`${Number(r.isIntersecting)},${r.intersectionRatio}`), now()));
            }
          } finally {
            landed();
          }
        });
        el.exactIntersect = () => {
          stop();
          landed();
        };
        const bound = setTimeout(landed, globalThis.__exactFirstSizeBound ?? 2e3);
        first.then(() => clearTimeout(bound));
      }).catch((e) => {
        log(`intersect: ${e.message}`);
        landed();
      });
    } else if ((kind === "pointerdown" || kind === "pointerup" || kind === "pointercancel" || kind === "pointermove") && !el.exactPointer) {
      let p;
      el.exactPointer = true;
      const own = () => p ??= host.inputHandlers?.pointer(el, on, (k, r, e) => {
        if (views.get(id) !== el || retiredViews.has(el)) {
          return;
        }
        const outer = [host.pointerEvent, host.pointerDepth];
        host.pointerEvent = k === 31 ? null : e;
        host.pointerDepth = host.sending + 1;
        try {
          send(host.wasm.exact_dispatch(id, k, writeIn(r), now()));
        } finally {
          [host.pointerEvent, host.pointerDepth] = outer;
        }
      });
      el.exactPointerDown = (e, hold) => own()?.(e, hold);
      on("pointerover", () => own());
    } else if (kind === "toggle") {
      on(kind, (e) => send(host.wasm.exact_dispatch(id, 50, writeIn(`${e.oldState},${e.newState}`), now())));
    } else if (kind === "atompress") {
      on(kind, (e) => {
        const [k, source, href, start, end, ...held] = e.detail;
        send(host.wasm.exact_dispatch(id, 59, writeIn(`${start},${end},${[
          "Shift+",
          "Control+",
          "Alt+",
          "Meta+"
        ].filter((_, i) => held[i]).join("")}\n${k}\n${href}\n${source}`), now()));
      });
    } else if (kind === "beforeinput" || kind === "selectionchange" && sourceField(el)) {
      controlEvent(el, kind, on, (k, text, e) => {
        const outer = host.keyEvent;
        host.keyEvent = e;
        try {
          send(host.wasm.exact_dispatch(id, k, writeIn(text), now()));
        } finally {
          host.keyEvent = outer;
        }
      });
    } else if (kind === "selectionchange") {
      // its part of the page's selection (navigation.js `onSelection`): kind 35, offsets, rectangle count and coordinates, then text
      el.exactSelection = onSelection(el, (text, a, b, rects) => {
        if (views.get(id) === el && !retiredViews.has(el)) {
          send(host.wasm.exact_dispatch(id, 35, writeIn([
            a,
            b,
            rects.length,
            ...rects.flatMap((r) => r.slice(0, 4)),
            text
          ].join(",")), now()));
        }
      });
    } else if (kind === "copy" || kind === "cut" || kind === "paste") {
      // the clipboard's events at the focused node, the nearest handler's (spreadsheet F4); a field's own paste proceeds; a paste's files are minted `doc:` handles at once (57: their count, a line each, then the text; documents-glue.js `pasted`), the driver's standing in under the agent
      if (kind === "paste") {
        documentsGlue();
      }
      atBody(kind, on(kind, (e) => {
        e.stopPropagation();
        const outer = host.keyEvent;
        host.keyEvent = e;
        try {
          const text = e.clipboardData?.getData("text/plain") ?? "", driver = agentMode ? globalThis.exact.agentPaste : null;
          globalThis.exact.agentPaste = null;
          const files = kind === "paste" && (e.clipboardData?.files?.length || driver) ? globalThis.exact.documents?.pasted(e.clipboardData, driver) ?? [] : [];
          send(host.wasm.exact_dispatch(id, files.length ? 57 : 32 + [
            "copy",
            "cut",
            "paste"
          ].indexOf(kind), writeIn(files.length ? `${files.length}\n${files.join("\n")}\n${text}` : text), now()));
        } finally {
          host.keyEvent = outer;
        }
      }));
    } else if ([
      "contextmenu",
      "dblclick",
      "wheel",
      "drop",
      "beforeunload",
      "dragenter",
      "dragover",
      "dragleave"
    ].includes(kind)) {
      // with their records (input-glue `mouse`; studio diary R22, R3, R19, R17); a running wheel or beforeunload is the event its `preventDefault()` prevents
      const fire = (n, line, e) => {
        const outer = host.keyEvent;
        host.keyEvent = e;
        try {
          send(host.wasm.exact_dispatch(id, n, writeIn(line), now()));
        } finally {
          host.keyEvent = outer;
        }
      };
      const live = () => views.get(id) === el && !retiredViews.has(el);
      const disabled = () => el.matches(":disabled") || (el.hasAttribute("disabled") && el.getAttribute("disabled") !== "false");
      const dragLine = (e) => host.inputHandlers?.dragLine(el, e) ?? globalThis.exact?.documents?.dragLine?.(el, e);
      const go = (k, e) => {
        if (host.inputHandlers) return host.inputHandlers.mouse(el, k, e, (n, line) => { if (live()) fire(n, line, e); });
        if ((k === "drop" || k === "dragenter" || k === "dragover-heard") && host.inputReady && !disabled() && !inertAncestor(el)) {
          if (globalThis.exact?.documents?.dragEvent) {
            globalThis.exact.documents.dragEvent(k, el, e, {
              fire: (n, line) => { if (live()) fire(n, line, e); },
              line: (_el, ev) => dragLine(ev),
              live,
              track,
              glue: () => documentsGlue(),
              say: log,
            });
          } else if (k === "drop" && e.exactEarlyDrop?.el === el) {
            earlyDeliverDrop(el, e, e.exactEarlyDrop, {
              fire: (n, line) => { if (live()) fire(n, line, e); },
              live,
              track,
              glue: () => documentsGlue(),
              say: log,
            });
          }
        }
      };
      if (kind === "beforeunload") {
        el.exactUnload = new AbortController();
        addEventListener(kind, (e) => go(kind, e), { signal: el.exactUnload.signal });
      } else if (kind === "dragenter" || kind === "dragleave" || kind === "dragover") {
        const generation = host.incarnation;
        const current = () => generation === host.incarnation;
        const line = (e) => dragLine(e) ?? earlyDragLine(el, e);
        const allowed = () => live() && host.inputReady && !disabled() && !inertAncestor(el);
        // An exit animation keeps the element after the runner has removed its view.
        const retain = (entering) => { if (current()) host.wasm.exact_drag_visit(id, Number(entering)); };
        const leave = (e) => { if (current()) fire(56, `${e.exactLine ?? line(e)}\n${JSON.stringify(e.exactTypes ?? [])}`, e); };
        // LLP 1094.000 D18: dragover comes from the tracker at a display frame.
        const hover = (e) => {
          if (host.inputHandlers || globalThis.exact?.documents?.dragEvent) return go(kind === "dragover" ? "dragover-heard" : kind, e);
          if (allowed()) {
            fire(kind === "dragover" ? 71 : 55, kind === "dragover"
              ? `${e.exactLine ?? line(e)}\n${e.exactAnswer}\n${JSON.stringify(e.exactTypes ?? [])}`
              : `${e.exactLine ?? line(e)}\n${JSON.stringify(e.exactTypes ?? [])}`, e);
          }
        };
        const ending = kind === "dragleave";
        const handler = ending ? leave : hover;
        if (globalThis.exact?.documents?.hearDrags) {
          globalThis.exact.documents.hearDrags(el, kind, allowed, handler, line, ending ? retain : undefined);
        } else {
          (el.exactEarlyDrags ??= { kinds: new Map(), allowed, capture: line }).kinds.set(kind, handler);
          if (ending) el.exactEarlyDrags.retainLeave = retain;
          host.hasDropTarget = true;
          const targetDoc = el.ownerDocument ?? globalThis.document;
          if (host.inputHandlers?.guardDrop) host.inputHandlers.guardDrop(targetDoc);
          else guardEarlyRefusal(targetDoc);
          if (kind === "dragover" && targetDoc) earlyStateOf(targetDoc).hovering.add(new WeakRef(el));
          targetDoc?.[EARLY_STATE]?.owe?.(true);
          documentsGlue().then(() => globalThis.exact.documents.hearDrags(el, kind, allowed, handler, line, ending ? retain : undefined));
        }
      } else {
        on(kind, (e) => go(kind, e));
      }
      if (kind === "drop") {
        // The single document-level owner in documents-glue.js owns dragenter/dragover/drop verdicts (LLP 1094.002 D3).
        // Before documents-glue.js loads, input-glue.js's full guard (or the zero-import early guard) blocks dropAccept="none".
        el.exactDrop = { allowed: () => live() && host.inputReady && !disabled() && !inertAncestor(el), capture: (e) => dragLine(e) };
        host.hasDropTarget = true;
        if (globalThis.exact?.documents?.registerDrop) globalThis.exact.documents.registerDrop(el);
        else {
          const targetDoc = el.ownerDocument ?? globalThis.document;
          if (host.inputHandlers?.guardDrop) host.inputHandlers.guardDrop(targetDoc);
          else guardEarlyRefusal(targetDoc);
          targetDoc?.[EARLY_STATE]?.owe?.(true);
          documentsGlue().then(() => globalThis.exact.documents.registerDrop(el));
        }
      }
    } else if (kind === "dragstart" || kind === "dragend") {
      // A drag of the node itself, which drag-out.js tells a node so marked (LLP 1094.000 D16): the point it began at,
      // and at its end what it did
      el.exactDragEvents = true;
      on(`exact${kind}`, ({ detail: d }) => {
        if (views.get(id) !== el || retiredViews.has(el)) {
          return;
        }
        const line = `${d.x},${d.y},${d.cx},${d.cy},${d.shift ? "Shift+" : ""}${d.ctrl ? "Control+" : ""}${d.alt ? "Alt+" : ""}${d.meta ? "Meta+" : ""}`;
        send(host.wasm.exact_dispatch(id, kind === "dragstart" ? 69 : 70, writeIn(kind === "dragend" ? `${line}\n${d.effect}` : line), now()));
      });
    } else if ((kind === "change" || kind === "cancel") && el.type === "file") {
      // a picker's files, or its dismissal (LLP 1069.002 D2, D3)
      on(kind, () => {
        const p = picker().then((m) => kind === "change" ? m.change(el, id) : m.cancel(id));
        inflight.add(p);
        p.finally(() => inflight.delete(p));
      });
    } else if (kind === "input" || kind === "change" || kind === "select" && !el.exactMarkup) {
      // navigation.js `controlEvent`: a control's value, a text field's selection
      controlEvent(el, kind, on, (k, text) => {
        const outer = host.inputField;
        if (kind === "input") host.inputField = el;
        try { return send(host.wasm.exact_dispatch(id, k, writeIn(text), now())); }
        finally { host.inputField = outer; }
      });
    } else if (kind === "hover") {
      // pointerenter/pointerleave: the element's own, not a bubbling mouseover. A finger has no hover, as on iOS
      // (LLP 1008): its tap sends both around itself.
      on("pointerenter", (e) => e.pointerType === "touch" || send(host.wasm.exact_dispatch(id, 2, 0, now())));
      on("pointerleave", (e) => e.pointerType === "touch" || send(host.wasm.exact_dispatch(id, 3, 0, now())));
    } else if (kind === "focusin" || kind === "focusout") {
      on(kind, (e) => {
        if (e.exactStopped) {
          return;
        }
        const target = e.target?.exactExitId ?? e.target?.id ?? "", related = e.relatedTarget?.exactExitId ?? e.relatedTarget?.id, outer = host.keyEvent;
        host.keyEvent = e;
        try {
          send(host.wasm.exact_dispatch(id, kind === "focusin" ? 46 : 47, writeIn(`${encoder.encode(target).length}:${target}${related === undefined ? "0" : `1${related}`}`), now()));
        } finally {
          host.keyEvent = outer;
        }
      });
    } else if (kind === "close") {
      on(kind, () => send(host.wasm.exact_dispatch(id, 49, 0, now())));
    } else if (kind === "scrollend") {
      const sendEnd = () => send(host.wasm.exact_dispatch(id, 51, 0, now()));
      on(kind, () => { if (!pageScroller(el)) sendEnd(); });
      (el.exactDocScrollEnd ??= new Set()).add(() => {
        if (views.get(id) === el && !retiredViews.has(el) && host.inputReady) sendEnd();
      });
    } else if (kind === "focus" || kind === "blur") {
      on(kind, () => {
        const dispatch = () => send(host.wasm.exact_dispatch(id, kind === "focus" ? 4 : 5, 0, now()));
        kind === "blur" ? focus.blur(el, dispatch) : dispatch();
      });
    } else if (kind === "key" || kind === "keycapture" || kind === "keyup") {
      // `keycapture` (kind 44) hears keydown outermost first; `key` (6) and `keyup` (43) bubble with the web's key name (`e.key`).
      atBody(kind, on(kind === "keyup" ? "keyup" : "keydown", (e) => {
        if (e.exactStopped || kind === "keycapture" && e.exactFlowCapture && !e.exactFlowCapture.includes(el)) {
          return;
        }
        const outer = host.keyEvent;
        host.keyEvent = e;
        try {
          const n = writeIn(keyChord(e));
          send(host.wasm.exact_dispatch(id, kind === "keycapture" ? 44 : kind === "key" ? 6 : 43, n, now()));
        } finally {
          host.keyEvent = outer;
        }
      }, kind === "keycapture"));
    }
    if (kind === "submit" && el.tagName !== "TEXTAREA" && !el.exactMarkup) {
      // The web's implicit submission: Enter in a text input submits — here
      // to the node's `submit` handler, no form needed (and no reload). It is Enter's default: after every `key` handler on the path (the window's listener is last), unless one prevented it.
      on("keydown", (e) => {
        if (e.key === "Enter" && !e.isComposing && e.keyCode !== 229 && !e.exactSubmit) {
          e.exactSubmit = true;
          addEventListener("keydown", (w) => {
            if (w !== e || e.defaultPrevented) {
              return;
            }
            const run = () => {
              if (run.done) {
                return;
              }
              run.done = true;
              el.removeEventListener("keydown", run, true);
              el.removeEventListener("beforeinput", run, true);
              if (views.get(id) === el) {
                send(host.wasm.exact_dispatch(id, 7, 0, now()));
              }
            };
            el.addEventListener("keydown", run, true);
            if (e.target.localName !== "textarea" && !e.target.isContentEditable) {
              el.addEventListener("beforeinput", run, true);
            }
            setTimeout(run);
          }, { once: true });
        }
      });
    }
  }
}
