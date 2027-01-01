const marker = 'data-exact-uniform-rounded';
const selector = `[${marker}]`;
const sheet = document.querySelector('style[data-exact-uniform-style]')?.sheet;
const owners = new Map();
const vacancies = [];
const scheme = matchMedia('(prefers-color-scheme: dark)');
const forced = matchMedia('(forced-colors: active)');

async function image(radius, rgb) {
  const width = 2 * radius + 1;
  const pixels = new Uint8Array(width * width * 4);
  for (let y = 0; y < width; y++) {
    for (let x = 0; x < width; x++) {
      const at = (y * width + x) * 4;
      pixels.set(rgb, at);
      pixels[at + 3] = cornerCoverage(radius, Math.min(x, width - x - 1),
        Math.min(y, width - y - 1));
    }
  }
  const bytes = await uniformPng(width, width, pixels);
  let binary = '';
  for (const byte of bytes) binary += String.fromCharCode(byte);
  const picture = new Image();
  picture.src = `data:image/png;base64,${btoa(binary)}`;
  await picture.decode();
  return picture.src;
}

function status(owner, state) {
  if (state.shown) {
    const id = String(state.slot.id);
    if (owner.dataset.exactUniformReady !== id) owner.dataset.exactUniformReady = id;
    delete owner.dataset.exactUniformFallback;
  } else if (state.reason && owner.dataset.exactUniformFallback !== state.reason) {
    owner.dataset.exactUniformFallback = state.reason;
  }
}

function fallback(owner, state, reason) {
  state.key = null;
  state.flight = null;
  state.shown = false;
  state.reason = reason;
  state.slot.rule.style.cssText = '';
  delete owner.dataset.exactUniformReady;
  status(owner, state);
}

function refresh(owner, decoded) {
  const state = owners.get(owner);
  if (!state || !owner.isConnected || !owner.hasAttribute(marker)) return;
  delete owner.dataset.exactUniformReady;
  const scale = devicePixelRatio;
  if (forced.matches) return fallback(owner, state, 'forced-colors');
  if (!Number.isInteger(scale)) return fallback(owner, state, 'fractional-scale');

  const style = getComputedStyle(owner);
  const corner = style.borderTopLeftRadius;
  const length = /^(\d+(?:\.\d+)?)px$/.exec(corner);
  const radius = length ? Number(length[1]) * scale : 0;
  if (!Number.isInteger(radius) || radius <= 0 || radius > 64 ||
      [style.borderTopRightRadius, style.borderBottomRightRadius, style.borderBottomLeftRadius]
        .some(other => other !== corner)) return fallback(owner, state, 'radius');

  const color = style.backgroundColor;
  const rgb = /^rgb\((\d+),\s*(\d+),\s*(\d+)\)$/.exec(color)?.slice(1).map(Number);
  if (!rgb) return fallback(owner, state, 'color');
  const {x, y, width, height} = owner.getBoundingClientRect();
  if (Math.min(width, height) * scale < 2 * radius + 1 ||
      ![x, y, width, height].every(value => Math.abs(value * scale - Math.round(value * scale)) < 0.001)) {
    return fallback(owner, state, 'geometry');
  }

  const key = `${scale}/${radius}/${color}`;
  if (state.key === key) {
    if (decoded) {
      const rule = state.slot.rule.style;
      rule.setProperty('--exact-uniform-image', `url("${decoded}")`);
      rule.setProperty('--exact-uniform-slice', String(radius));
      rule.setProperty('--exact-uniform-radius', corner);
      rule.setProperty('--exact-uniform-fill', color);
      state.flight = null;
      state.shown = true;
    }
    status(owner, state);
    return;
  }
  state.key = key;
  state.shown = false;
  state.reason = 'pending';
  status(owner, state);
  const flight = state.flight = image(radius, rgb);
  const current = () => owners.get(owner) === state && owner.isConnected &&
    owner.hasAttribute(marker) && state.flight === flight;
  flight.then(url => {
    if (current()) refresh(owner, url);
  }, () => {
    if (current()) fallback(owner, state, 'image-unavailable');
  });
}

const resize = typeof ResizeObserver === 'function' && new ResizeObserver(entries => {
  for (const {target} of entries) refresh(target);
});

function mount(owner) {
  if (!owner.isConnected || owners.has(owner)) return;
  if (!sheet || !resize || typeof CompressionStream !== 'function') {
    owner.dataset.exactUniformFallback = 'paint-unavailable';
    return;
  }
  let slot = vacancies.pop();
  if (!slot) {
    const id = sheet.cssRules.length;
    sheet.insertRule(`[data-exact-uniform-ready="${id}"]{}`, id);
    slot = {id, rule: sheet.cssRules[id]};
  }
  const state = {slot};
  state.attributes = new MutationObserver(records => {
    if (records.some(({attributeName}) => attributeName === 'style' || attributeName === 'class')) {
      refresh(owner);
    } else if (owner.hasAttribute(marker)) {
      // A retained list element can lose attributes that are absent from its new row.
      status(owner, state);
    }
  });
  state.attributes.observe(owner, {attributeFilter: [
    'style', 'class', 'data-exact-uniform-ready', 'data-exact-uniform-fallback',
  ]});
  owners.set(owner, state);
  resize.observe(owner);
}

function retire(owner) {
  const state = owners.get(owner);
  if (!state || owner.isConnected && owner.hasAttribute(marker)) return;
  state.attributes.disconnect();
  state.slot.rule.style.cssText = '';
  delete owner.dataset.exactUniformReady;
  delete owner.dataset.exactUniformFallback;
  resize.unobserve(owner);
  owners.delete(owner);
  vacancies.push(state.slot);
}

function visit(node, operation) {
  if (node.nodeType !== Node.ELEMENT_NODE) return;
  if (node.matches(selector)) operation(node);
  for (const owner of node.querySelectorAll(selector)) operation(owner);
}

function refreshAll() {
  for (const owner of owners.keys()) refresh(owner);
}

for (const owner of document.querySelectorAll(selector)) mount(owner);
const mounts = new MutationObserver(records => {
  for (const record of records) {
    if (record.type === 'attributes') {
      const {target} = record;
      if (target.hasAttribute(marker)) mount(target);
      else retire(target);
    } else {
      for (const node of record.removedNodes) visit(node, retire);
      for (const node of record.addedNodes) visit(node, mount);
    }
  }
});
mounts.observe(document.body, {childList: true, subtree: true, attributeFilter: [marker]});
new MutationObserver(refreshAll).observe(document.documentElement, {
  attributes: true, attributeFilter: ['style'],
});
scheme.addEventListener('change', refreshAll);
forced.addEventListener('change', refreshAll);
window.addEventListener('resize', refreshAll);
