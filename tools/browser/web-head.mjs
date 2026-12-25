import schema from './app.schema.json' with {type: 'json'};

const record = value => value && typeof value === 'object' && !Array.isArray(value);

export function validSiteMap(map) {
  if (!record(map) || Object.keys(map).some(k => k !== 'imports' && k !== 'scopes')) return false;
  const {imports = {}, scopes = {}} = map;
  return record(scopes) && [imports, ...Object.values(scopes)].every(group =>
    record(group) && Object.keys(group).every(key => !key.startsWith('regions/')));
}

function validResource(path, script) {
  if (typeof path !== 'string') return false;
  if (URL.canParse(path)) {
    const url = new URL(path);
    return /^https?:$/.test(url.protocol) && !url.username && !url.password;
  }
  const local = path.split(/[?#]/, 1)[0].replace(/^\/?(?:\.\/)+/, '');
  return /^\/?assets\/[A-Za-z0-9._/-]+$/.test(local) && (script ? /\.m?js$/ : /\.css$/).test(local);
}

// A `rel`'s tokens: HTML reads it as a set of space-separated, ASCII case-insensitive keywords.
const rels = (a) => typeof a.rel === 'string' ? a.rel.toLowerCase().split(/[\t\n\f\r ]+/).filter(Boolean) : [];

const folded = (value) => typeof value === 'string' ? value.trim().toLowerCase() : value;

/** What Exact writes into a page's head itself, or reads there, which `host.web.head` may not write again, since a
 * second one conflicts with it or is read in its place: each a test of the entry's attributes (names in lower case,
 * `true` as ''), with where Exact's comes from. Values are folded to lower case where HTML matches them so (`rel`, a
 * MIME type, a meta's `name` or `property`), and a URL's are not. */
const OWN_HEAD = [
  ['meta', (a) => a.charset !== undefined || /^(charset|viewport)$/.test(folded(a.name)), 'the web build'],
  ['meta', (a) => /^(description|robots)$/.test(folded(a.name)) || [a.name, a.property].some(v => /^(og|twitter):/.test(folded(v))), 'the Contract `head` element'],
  ['meta', (a) => folded(a.name) === 'theme-color', "app.json's theme_color"],
  ['meta', (a) => folded(a.name) === 'color-scheme', "app.json's userInterfaceStyle"],
  // `exact-native` (the page's native modules) and `exact-dev-generation` (the dev loop's build), which the runtime reads.
  ['meta', (a) => folded(a.name)?.startsWith('exact-'), 'the web build'],
  ['link', (a) => rels(a).includes('canonical'), 'the Contract `head` element'],
  ['link', (a) => rels(a).some((rel) => rel === 'icon' || rel === 'manifest'), "app.json's icons and the web build's manifest.json"],
  // `application/vnd.exact.checkpoint` and the other types of Exact's own data, which the runtime reads from the first
  // such element in the document (the renderers' checkpoint; the wasm target's `alternate` envelope link).
  ['script', (a) => folded(a.type)?.startsWith('application/vnd.exact.'), 'the renderers'],
  ['link', (a) => folded(a.type)?.startsWith('application/vnd.exact.'), 'the web build'],
];

/** Why each of `host.web.head`'s entries cannot be written, naming the entry (LLP 1048.000 D3): what `readManifest`
 * says in place of the schema's, whose alternatives say only that an entry fits none. An attribute's name is an XML
 * name in ASCII, as `setAttribute` takes and the HTML tokenizer reads whole; one name twice, in any case, is refused. */
export function webHeadProblems(manifest) {
  const head = manifest.host?.web?.head;
  if (head === undefined) return [];
  if (!Array.isArray(head)) return ['host.web.head: expected a list of tags'];
  let moduleSeen = false, mapSeen = false;
  return head.flatMap((entry, i) => {
    const at = `host.web.head[${i}]`, keys = entry && typeof entry === 'object' && !Array.isArray(entry) ? Object.keys(entry) : null;
    if (keys?.length !== 1) return [`${at}: ${JSON.stringify(entry)} is not one tag; use script, style, link or meta`];
    const [tag] = keys, attrs = entry[tag];
    if (!['script', 'style', 'link', 'meta'].includes(tag)) return [`${at}: ${tag} is not a tag the head takes (script, style, link, meta)`];
    if (!attrs || typeof attrs !== 'object' || Array.isArray(attrs)) return [`${at}.${tag}: expected an object of attributes`];
    const said = Object.create(null);
    const problems = Object.entries(attrs).flatMap(([name, value]) => {
      if (name === 'text') {
        if (tag === 'script' && value && typeof value === 'object') return [];
        if (!['script', 'style'].includes(tag) || typeof value !== 'string') return [`${at}.${tag}.text: use text for script or style`];
        if (/<!--|<\/script|\0/i.test(value) || tag === 'style' && /<\/style/i.test(value)) {
          return [`${at}.${tag}.text: escape the opening < of comments and closing tags and remove null characters`];
        }
        return [];
      }
      if (!/^[A-Za-z_:][A-Za-z0-9_:.-]*$/.test(name)) return [`${at}.${tag}: ${JSON.stringify(name)} is not an attribute name`];
      const lower = name.toLowerCase();
      if (Object.hasOwn(said, lower)) return [`${at}.${tag}: ${JSON.stringify(name)} is the attribute ${JSON.stringify(lower)} again`];
      said[lower] = typeof value === 'string' ? value : value === true ? '' : undefined;
      return typeof value !== 'string' && value !== true ? [`${at}.${tag}.${name}: ${JSON.stringify(value)}; an attribute is a string, or true for a bare one such as async`] : [];
    });
    if (tag === 'meta' && Object.hasOwn(said, 'http-equiv')) problems.push(`${at}: remove http-equiv. Exact sets the policy and a second one can only narrow it. Use host.web.csp`);
    if (tag === 'script') {
      if (folded(said.type) === 'importmap') {
        let map = attrs.text;
        if (typeof map === 'string') {
          try { map = JSON.parse(map); } catch { map = null; }
        }
        if (moduleSeen || mapSeen || Object.hasOwn(said, 'src')) problems.push(`${at}: put one inline importmap before every module script`);
        if (!validSiteMap(map)) problems.push(`${at}: use imports and scopes. Exact reserves regions/ and supplies module integrity`);
        mapSeen = true;
      }
      if ('src' in said && 'text' in attrs) problems.push(`${at}: give a script either src or text`);
      moduleSeen ||= folded(said.type) === 'module';
    }
    const key = tag === 'script' ? 'src' : tag === 'link' && rels(said).includes('stylesheet') ? 'href' : null;
    if (key && key in said && !validResource(said[key], tag === 'script')) problems.push(`${at}: use an assets/ path or absolute HTTP(S) URL for ${key}`);
    for (const [own, writes, from] of OWN_HEAD) if (own === tag && writes(said)) problems.push(`${at}: Exact writes this ${tag} itself, from ${from}`);
    return problems;
  });
}

export function webHead(manifest) {
  const problems = webHeadProblems(manifest);
  if (problems.length) throw new Error(`app.json:\n  ${problems.join('\n  ')}`);
  const escape = (value) => value.replace(/&/g, '&amp;').replace(/"/g, '&quot;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
  return (manifest.host?.web?.head ?? []).map((entry) => {
    const [[tag, { text, ...attrs }]] = Object.entries(entry);
    const open = `<${tag}${Object.entries(attrs).map(([name, value]) => value === true ? ` ${name}` : ` ${name}="${escape(value)}"`).join('')}>`;
    return tag === 'script' || tag === 'style' ? `${open}${typeof text === 'object' ? JSON.stringify(text).replaceAll('<', '\\u003C') : text ?? ''}</${tag}>\n` : `${open}\n`;
  }).join('');
}

/** After the root, before the runtime: a classic script also precedes a capture script's deferred import. */
export function webAudioSession(manifest) {
  return manifest.audio_session ? '<script src="./audio-session.js"></script>\n' : '';
}

export function webCspProblems(manifest) {
  const {csp, cspReportOnly} = manifest.host?.web ?? {};
  const hint = 'Use host.web.csp, where the web build takes a list of origins per directive.';
  if (cspReportOnly !== undefined) return ['host.web.cspReportOnly: ' + hint];
  if (csp === undefined) return [];
  if (!csp || typeof csp !== 'object' || Array.isArray(csp)) return [hint];
  return Object.entries(csp).flatMap(([name, values]) =>
    Object.hasOwn(schema.$defs.webCsp.properties, name) && Array.isArray(values) && values.every(value => typeof value === 'string'
      && /^(?:https?|wss?):\/\/[a-zA-Z0-9.\[\]:-]+$/.test(value) && !value.endsWith(':') && URL.canParse(value))
      ? [] : [`host.web.csp.${name}: ${hint}`]);
}

/** What the render server reads at start (`.gen/csp.json`): the app's part of each policy, or `null` when it says
 * none. Throws on a policy `webCspProblems` refuses. */
export function webCspFile(manifest) {
  const problems = webCspProblems(manifest);
  if (problems.length) throw new Error(`app.json:\n  ${problems.join('\n  ')}`);
  const csp = manifest.host?.web?.csp;
  return csp ? JSON.stringify({csp}) + '\n' : null;
}
