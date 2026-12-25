// Runs a built page's own script over a small DOM, answers its one request
// with the given rows, and prints the text of every element with a test id.
// Read from stdin: {pages, rows}; prints one map of texts a page. The
// expression check (web/src/expr_tests.rs) holds this to the hostless
// engine; Chrome is the hourly comparison.
import vm from 'node:vm';

class Node {
  constructor(tag) { this.tagName = tag.toUpperCase(); this.childNodes = []; this.attrs = {}; this.dataset = {}; this.parentElement = null; }
  get children() { return this.childNodes.filter(n => n instanceof Node); }
  get firstElementChild() { return this.children[0] ?? null; }
  get nextElementSibling() { const a = this.parentElement.children; return a[a.indexOf(this) + 1] ?? null; }
  get textContent() { return this.childNodes.map(n => typeof n === 'string' ? n : n.textContent).join(''); }
  set textContent(v) { for (const n of this.children) n.parentElement = null; this.childNodes = [String(v)]; }
  setAttribute(k, v) { this.attrs[k] = String(v); if (k.startsWith('data-')) this.dataset[k.slice(5)] = String(v); }
  getAttribute(k) { return this.attrs[k] ?? null; }
  removeAttribute(k) { delete this.attrs[k]; }
  insertBefore(n, cursor) { n.remove(); n.parentElement = this; const i = cursor ? this.childNodes.indexOf(cursor) : -1; if (i < 0) this.childNodes.push(n); else this.childNodes.splice(i, 0, n); }
  append(n) { this.insertBefore(n, null); }
  remove() { if (this.parentElement) { const a = this.parentElement.childNodes; a.splice(a.indexOf(this), 1); this.parentElement = null; } }
  contains(n) { return n === this || this.children.some(c => c.contains(n)); }
  addEventListener() {}
  replaceWith() { this.remove(); }
}

const { pages, rows } = JSON.parse(await Bun.stdin.text());
const results = [];
for (const html of pages) results.push(await run(html));
console.log(JSON.stringify(results));

async function run(html) {
  const root = new Node('body');
  root.isConnected = true;
  const scripts = [...html.matchAll(/<script>([\s\S]*?)<\/script>/g)].map(m => m[1]);
  const document = {
    get currentScript() { return Object.assign(new Node('script'), { parentElement: root, parentNode: root }); },
    createElement: tag => new Node(tag),
    head: { insertAdjacentHTML() {} },
    addEventListener() {},
  };
  const context = vm.createContext({structuredClone,
    document, console, crypto, AbortController, Promise, queueMicrotask, setTimeout, clearTimeout,
    location: { pathname: '/', search: '', hash: '' }, history: { state: null, replaceState() {}, pushState() {} },
    addEventListener() {}, performance,
    fetch: async () => ({ status: 200, text: async () => rows }),
  });
  const texts = {};
  try {
    for (const script of scripts) vm.runInContext(script, context);
    for (let i = 0; i < 5; i++) await new Promise(resolve => setTimeout(resolve, 0));
    const walk = n => { if (n.attrs['data-testid'] !== undefined) texts[n.attrs['data-testid']] = n.textContent; n.children.forEach(walk); };
    walk(root);
  } catch (error) {
    texts.error = String(error?.stack ?? error);
  }
  return texts;
}
