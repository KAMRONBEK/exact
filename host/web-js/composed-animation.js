// Embedded only for a binding lowered from computed `animation-*` longhands
// (contract/lower `compose_animation`, motion/src/animation/parse.rs
// `grammar_composed`). Validates each evaluated longhand strictly against its
// own CSS grammar before emitting a single-animation shorthand, so no part can
// smuggle extra commas, keyframes names, or shorthand slots.
v => {
  if (v == null || typeof v !== "string" || !v.startsWith("\x1f")) return v;
  const parts = v.slice(1).split("\x1f");
  if (parts.length !== 8) return null;
  const { trim, number, easing, lower, time, num } = WORDS;
  const ident = s => /^(?:[A-Za-z_]|-(?![0-9]))[A-Za-z0-9_-]*$/.test(s)
    && s !== "-"
    && !["initial", "inherit", "unset", "revert", "revert-layer", "default"].includes(lower(s));
  const quoted = s => {
    if (s.length < 2) return false;
    const q = s[0];
    if ((q !== '"' && q !== "'") || s[s.length - 1] !== q) return false;
    for (let i = 1; i < s.length - 1; i++) {
      const c = s[i];
      if (c === "\\") { if (++i >= s.length - 1) return false; continue; }
      if (c === q || c === "\n" || c === "\r" || c === "\f") return false;
    }
    return true;
  };
  const rawName = trim(parts[0]);
  if (!rawName || !(ident(rawName) || quoted(rawName))) return null;
  const name = lower(rawName) === "none" ? "none" : quoted(rawName) ? rawName.slice(1, -1) : rawName;
  const fmt = x => Number.isFinite(Math.fround(x)) ? num(x) : String(x);
  const dur = time(trim(parts[1]));
  if (!Number.isFinite(dur) || dur < 0) return null;
  const ease = easing(lower(trim(parts[2])), true);
  if (typeof ease !== "string") return null;
  const del = time(trim(parts[3]));
  if (!Number.isFinite(del)) return null;
  const rawCount = trim(parts[4]), countWord = lower(rawCount);
  let count;
  if (countWord === "infinite") {
    count = "infinite";
  } else {
    const n = number(rawCount);
    if (!Number.isFinite(n) || n < 0) return null;
    count = fmt(n);
  }
  const dir = lower(trim(parts[5]));
  if (!["normal", "reverse", "alternate", "alternate-reverse"].includes(dir)) return null;
  const fill = lower(trim(parts[6]));
  if (!["none", "forwards", "backwards", "both"].includes(fill)) return null;
  const play = lower(trim(parts[7]));
  if (play !== "running" && play !== "paused") return null;
  if (name === "none") return "none";
  return `${fmt(dur)}s ${ease} ${fmt(del)}s ${count} ${dir} ${fill} ${play} ${ident(name) ? name : JSON.stringify(name)}`;
}
