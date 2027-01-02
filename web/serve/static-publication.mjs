import {createHash} from 'node:crypto';
import {lstatSync, readFileSync, realpathSync} from 'node:fs';
import {readFile, realpath} from 'node:fs/promises';
import {resolve} from 'node:path';
import {validSiteMap} from '../../tools/browser/web-head.mjs';
import {sha256, webRequestURL} from '../../tools/browser/origin.mjs';
import {canonical, decodedPath, enc, escapePath, matchesShape, patternShape} from './route-pattern.js';

const HTML = /\.html?$/i;
const hashes = "(?: 'sha256-[A-Za-z0-9+/]{43}=')";
const origin = ' (?:https?|wss?)://[a-zA-Z0-9.\\[\\]:-]+';
// A `net.websocket` grant can also name a scheme, or every host below a domain.
const sockets = ' wss?:(?://\\*\\.[a-zA-Z0-9.:-]+)?';
const policyShape = (head, views) => new RegExp(
  "^script-src 'self'" + hashes + "*( blob:)?( 'wasm-unsafe-eval')?"
  + (head ? '(?:' + origin + ')*' : '')
  + (views ? "; style-src 'self'" + hashes + "*; frame-src 'none'" : '')
  + "; worker-src (?:'none'|'self'(?: blob:)?|blob:); object-src 'none'; base-uri 'none'; frame-ancestors 'self'"
  + (head ? "(?:; connect-src 'self'(?:" + origin + '|' + sockets + ")+(?: blob:)?)?(?:; img-src 'self' data:(?:" + origin + ")+(?: blob:)?)?" : '')
  + "(?![\\s\\S])");

/** Whether scripts can have `blob:` addresses. Workers and pictures have lists of their own. */
const loadsBlobs = policy => policy.split('; ')[0].includes(' blob:');

const RAW_TEXT = new Set(['script', 'style', 'textarea', 'title', 'noscript', 'iframe', 'xmp', 'noembed']);
const segments = path => path.slice(1).split('/');
function decode(part) {
  try {
    return decodeURIComponent(part);
  } catch {
    return null;
  }
}
const pathKey = parts => parts && JSON.stringify(parts);

// A query as the codec reads it: each pair is name=value, each name appears once, and
// names order by their UTF-8 bytes. Null when the codec would refuse the query.
function queryKey(query) {
  if (/[^\x21-\x7e]/.test(query)) return null;
  const values = new Map();
  for (const pair of query ? query.split('&') : []) {
    const at = pair.indexOf('=');
    const name = at < 0 ? null : decode(pair.slice(0, at)), value = at < 0 ? null : decode(pair.slice(at + 1));
    if (name === null || value === null || values.has(name)) return null;
    values.set(name, value);
  }
  return JSON.stringify([...values].sort(([a], [b]) => Buffer.compare(Buffer.from(a), Buffer.from(b))));
}

// Read the scripts from emitted HTML, `linked` when a file holds the body, skipping comments,
// quoted attributes and raw-text bodies that may themselves contain markup.
function* pageScripts(html) {
  let inHead = false;
  const tags = /<!--[\s\S]*?-->|<(\/?)([a-z][^\s/>]*)((?:[^>"']|"[^"]*"|'[^']*')*)>/gi;
  for (let tag; (tag = tags.exec(html));) {
    const name = tag[2]?.toLowerCase();
    if (name === 'head') inHead = !tag[1];
    if (tag[1] || !RAW_TEXT.has(name)) continue;
    const end = new RegExp('</' + name + '(?=[\\s/>])[^>]*>', 'gi');
    end.lastIndex = tags.lastIndex;
    const close = end.exec(html);
    if (!close) throw Error('Unclosed ' + name + ' in publication HTML');
    const body = html.slice(tags.lastIndex, close.index);
    tags.lastIndex = end.lastIndex;
    if (name !== 'script') continue;
    const attributes = new Map(Array.from(tag[3].matchAll(/([^\s=/>]+)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s>]+)))?/g),
      ([, key, double, single, bare]) => [key.toLowerCase(), double ?? single ?? bare ?? '']));
    const type = attributes.get('type')?.trim().toLowerCase();
    const regionBoot = attributes.has('data-exact-region-boot');
    if (regionBoot || type !== 'application/json' && type !== 'application/ld+json') {
      yield {body, type, regionBoot, inHead, linked: !regionBoot && attributes.has('src')};
    }
  }
}

function selectRow(shapes, parts) {
  return shapes.find(([pattern]) => matchesShape(pattern, parts))?.[1];
}

// Whether a route table row addresses the given route pattern. The notfound row, and a
// concrete URL that selects no pattern row, address the notfound route's empty pattern,
// unless the concrete URL matches the route's own pattern (e.g. prerendered `pages=` routes).
function servesPattern(row, pattern, shapes) {
  if (row.notfound) return true;
  if (typeof row.pattern === 'string') return canonical(row.pattern) === canonical(pattern);
  const parts = decodedPath(canonical(row.url).split('?', 1)[0]);
  const selected = selectRow(shapes, parts);
  if (selected) return canonical(selected.pattern) === canonical(pattern);
  return pattern === '' || matchesShape(patternShape(pattern), parts);
}

// The manifest starts the continuation or follows its address in the client shell.
function continuationPaths(source) {
  const prefix = 'const regionPaths=', map = 'new Map(';
  if (!source.startsWith(prefix)) throw Error('The region continuation must begin with its template manifest');
  const literal = source.startsWith(map, prefix.length), start = prefix.length + (literal ? map.length : 0);
  let depth = 0, end = -1;
  for (let i = start, string = false; i < source.length && end < 0; i++) {
    const c = source[i];
    if (string) {
      if (c === '\\') i++;
      else if (c === '"') string = false;
    } else if (c === '"') string = true;
    else if (c === '{' || c === '[') depth++;
    else if ((c === '}' || c === ']') && --depth === 0) end = i + 1;
  }
  const close = literal ? ');' : ';';
  if (end < 0 || !source.startsWith(close, end)) throw Error('The region continuation has a malformed template manifest');
  const value = JSON.parse(source.slice(start, end));
  const entries = literal ? value : Object.entries(value);
  if (!Array.isArray(entries) || entries.some(pair => !Array.isArray(pair) || pair.length !== 2
      || pair.some(text => typeof text !== 'string'))) {
    throw Error('The region continuation has a malformed template manifest');
  }
  return new Map(entries);
}

// The region module a script declares in its first statement, `const <name>=` and a JSON
// string, or undefined when it begins otherwise. Read at that one place.
function declaredModule(source, name) {
  const prefix = 'const ' + name + '=', end = source.indexOf(';', prefix.length);
  if (!source.startsWith(prefix)) return undefined;
  let path;
  try {
    path = end > 0 && JSON.parse(source.slice(prefix.length, end));
  } catch {}
  return typeof path === 'string' ? '/' + path : null;
}

// The continuation a shared region module (the press loader, the shared URL module) opens.
function openedContinuation(source, module) {
  const path = declaredModule(source, 'regionContinuation');
  if (!path) throw Error(module + ' must begin with the continuation it opens');
  return path;
}

function viewPolicies(bytes) {
  let policies;
  try {
    ({policies} = JSON.parse(bytes));
  } catch {}
  if (!policies || typeof policies !== 'object' || Array.isArray(policies)) throw Error('Malformed policies in sdui-csp.json');
  return policies;
}

// Validate against the site's checked policies, including the exact script hashes.
// Only a listener configured for the published frame origin can select this list.
function previewPolicies(result, policies, previewOrigin) {
  const {paths, editor} = result.web_previews ?? {};
  const valid = value => typeof value === 'string' && /^https:\/\/[a-z0-9-]+(?:\.[a-z0-9-]+)*(?::[0-9]+)?$/.test(value)
    && URL.canParse(value) && new URL(value).origin === value;
  if (!valid(paths) || !valid(editor) || paths === editor || paths !== previewOrigin) {
    throw Error('The preview origin must match web_previews.paths in the publication');
  }
  const previews = new Map(Object.entries(result.preview_policies ?? {}));
  if (!policies.size || previews.size !== policies.size) throw Error('Invalid recorded preview policies');
  for (const [file, policy] of policies) {
    if (previews.get(file) !== policy.replace("; frame-ancestors 'self'", "; frame-ancestors " + editor)) {
      throw Error('Invalid recorded preview policy for ' + file);
    }
  }
  return previews;
}

/** The adjacent build envelope records the served files and the policy of each split document.
 *  The two can move together: the digests tie them, not the folder that the build wrote. */
export function staticPublication(dist, {previewOrigin} = {}) {
  const record = dist + '.json';
  let envelope;
  try {
    envelope = JSON.parse(readFileSync(record, 'utf8'));
  } catch (error) {
    if (error instanceof SyntaxError) throw Error('Malformed build envelope ' + record, {cause: error});
    throw error;
  }
  const {exit_code: status, artifacts, result, receipt, verb} = envelope ?? {};
  // `exact build web` names the folder in its result, and the files as artifacts alone.
  const site = receipt?.tool === 'exact' && result?.target === 'web';
  const out = site ? result.bundle : receipt?.input?.out;
  if (!site && receipt?.tool !== 'exact-static-web' || verb !== 'build' || typeof out !== 'string' || !out) {
    throw Error('The build envelope must describe a static web build');
  }
  if (status !== 0 || !Array.isArray(artifacts) || !site && !Array.isArray(result?.files)) {
    throw Error('A successful static web build envelope is required');
  }
  const root = realpathSync(dist);
  const prefix = out.replace(/\/+$/, '') + '/';
  const listing = site ? artifacts.map(({path}) => String(path).slice(prefix.length)) : result.files.map(({file}) => file);
  const names = new Set(listing);
  if (!names.size) throw Error('The build envelope has an empty inventory');
  if (names.size !== listing.length) throw Error('The build envelope must record every file once');
  for (const file of names) {
    if (typeof file !== 'string' || /[\\\0]/.test(file) || file.split('/').some(part => !part || part === '.' || part === '..')) {
      throw Error('The build envelope names a file outside the publication');
    }
  }
  const files = new Map(artifacts.map(({path, revision}) => {
    const file = typeof path === 'string' && path.startsWith(prefix) && path.slice(prefix.length);
    if (!names.has(file) || !/^[0-9a-f]{64}$/.test(revision)) {
      throw Error('The build envelope must name the artifacts of this directory');
    }
    return [file, revision];
  }));
  if (files.size !== names.size || files.size !== artifacts.length) throw Error('The build envelope must record every artifact once');

  const listed = files.has('routes.json');
  if (listed !== !!lstatSync(resolve(root, 'routes.json'), {throwIfNoEntry: false})) {
    throw Error('The publication directory and envelope disagree about routes.json');
  }
  const checked = file => {
    const path = resolve(root, file);
    if (realpathSync(path) !== path) throw Error('Invalid publication file ' + file);
    const bytes = readFileSync(path);
    if (sha256(bytes) !== files.get(file)) throw Error('Publication file has changed: ' + file);
    return bytes;
  };
  const table = listed ? JSON.parse(checked('routes.json')) : [];
  const rows = Array.isArray(table) ? table : Object.entries(table).map(([url, document]) => ({url, document}));
  // A site with a table of redirects alone has its documents found by file.
  const routed = listed && !(rows.length && rows.every(row => row.redirect));

  // A publication whose table lists no documents records each authored status here.
  const statuses = new Map(Object.entries(result.statuses ?? {}));
  for (const [file, status] of statuses) {
    if (routed || !files.has(file) || !HTML.test(file) || !Number.isInteger(status) || status < 100 || status > 999) {
      throw Error('Invalid recorded status for ' + file);
    }
  }
  const permissions = result.permissions_policy;
  if (permissions !== undefined && !/^accelerometer=\((self)?\), gyroscope=\(\1\)(?![\s\S])/.test(permissions)) {
    throw Error('Invalid recorded permissions policy');
  }
  const reader = result.reader_policies;
  // A split client shell with a reader records the same policy under both names.
  const split = result.regions, splitReader = !!reader && split?.client_shell === true;
  if (reader && (split && (!splitReader || JSON.stringify(split.policies) !== JSON.stringify(reader))
      || !routed && Object.keys(reader).join() !== 'index.html')) {
    throw Error('Live Markdown requires a standalone publication');
  }
  const worker = result.reader_worker;
  if (worker !== undefined && (!reader || typeof worker !== 'string'
      || !/^[A-Za-z0-9_-]+\.mjs(?![\s\S])/.test(worker) || worker === 'index.mjs'
      || ![...files.keys()].some(file => /^exact-app-modules\/([0-9a-f]{12}\/)?index\.mjs$/.test(file)
        && files.has(file.replace('index.mjs', worker))))) {
    throw Error('Invalid recorded app worker');
  }
  // An inline Markdown parser has no Wasm file in the inventory. Older
  // readers always included it, even when they also declared a worker.
  const readerWasm = !!reader && !(worker && result.reader_wasm === false);
  const localWorkers = result.local_workers ?? false;
  const holds = directory => [...files.keys()].some(file => file.startsWith(directory));
  // A world whose build is not finished has only its marker.
  const worlds = [...files.keys()].some(file => /^worlds\/([0-9a-f]{64}\/worker\.mjs|ready\/[0-9a-f]{64}\.json)$/.test(file));
  if (localWorkers !== false && (localWorkers !== true || !worlds && !holds('assets/image-worker.') && !holds('assets/exact-turn.')
      && (!holds('exact-pkg/local/')
      || !holds('exact-app-modules/') && !holds('exact-pkg/barcode-scanner/') && !holds('exact-pkg/image-decoder/')))) {
    throw Error('Invalid recorded local workers');
  }
  // The build records the policies of pages with server-driven views in a file of the site.
  const views = files.has('sdui-csp.json') ? viewPolicies(checked('sdui-csp.json')) : undefined;
  const policies = new Map(Object.entries(views ?? result.regions?.policies ?? reader ?? {}));
  // The documents themselves run the module of gestures, the app's compiled code and the sound mixer of a game.
  const wasm = [...files.keys()].some(file => /^(?:motion\.[0-9a-f]{12}|assets\/app(?:-(?:rust|c|cpp|zig|laser|blood|swift|kotlin))?\.[0-9a-f]{12}|worlds\/[0-9a-f]{64}\/mixer)\.wasm$/.test(file));
  // The marker of a game whose build is not finished holds null. Its mixer can still be missing here.
  const unfinished = [...files.keys()].some(file => /^worlds\/ready\/[0-9a-f]{64}\.json$/.test(file) && JSON.parse(checked(file)) === null);
  // A worker started from text runs the module of a provider, of the app's sources or of a drawing.
  const blobWasm = [...files.keys()].some(file => /^(?:exact-pkg\/local\/[a-z0-9-]+\/[0-9a-f]{64}|exact-app-modules\/[0-9a-f]{12}\/exact-rust|drawers\/[A-Za-z0-9_-]{22}[0-9]+)\.wasm$/.test(file));
  const stateless = [...files.keys()].some(file => /^assets\/call\.[0-9a-f]{12}\.mjs$/.test(file));
  const head = !!(result.head_policies || result.web_previews);
  const shape = policyShape(head, !!views);
  const plain = new Map(Object.entries(result.head_policies ?? {}));
  for (const [file, policy] of plain) {
    if (policies.has(file)) throw Error('Duplicate recorded policy for ' + file);
    policies.set(file, policy);
  }
  for (const [file, policy] of policies) {
    if (!files.has(file) || !HTML.test(file) || typeof policy !== 'string' || !shape.test(policy)
        || /; worker-src 'self'[ ;]/.test(policy) !== (!!worker && !plain.has(file) || localWorkers || stateless || ['exact-offline.js', 'exact-oauth-worker.js', 'exact-pkg/notifications/push-worker.js'].some(file => files.has(file)))
        || (worker && loadsBlobs(policy))
        || /; worker-src [^;]*blob:;/.test(policy) !== (blobWasm || stateless)
        || !(unfinished && !wasm) && policy.includes(" 'wasm-unsafe-eval'") !== (blobWasm || wasm || readerWasm && !plain.has(file))) {
      if (blobWasm && typeof policy === 'string' &&
          (!policy.includes(" 'wasm-unsafe-eval'") || !/; worker-src [^;]*blob:;/.test(policy)) &&
          [...files.keys()].some(file => /^drawers\/[A-Za-z0-9_-]{22}[0-9]+\.wasm$/.test(file))) {
        const rebuild = result.request_server
          ? 'Repeat exact build web --release with --request-server and the original --public-source flags. Deploy both private files with the site and update the trusted SHA-256 pin.'
          : 'Rebuild from the app directory with exact build web --release --out dist --json > dist.json';
        throw Error('The recorded policy for ' + file + ' blocks web_drawers. ' + rebuild);
      }
      throw Error('Invalid recorded policy for ' + file);
    }
  }
  // A game's bundle can hold pages of its own. The app does not open them and records no policy for them.
  const gamePage = file => /^worlds\/[0-9a-f]{64}\//.test(file) && HTML.test(file) && !policies.has(file);
  const inventoried = (file, source) => {
    if (!files.has(file)) throw Error(source + ' is missing from the publication inventory: ' + file);
    return files.get(file);
  };
  const modules = new Map();
  const moduleTarget = (url, source) => {
    if (modules.has(url)) return modules.get(url);
    const name = typeof url === 'string' && /^\/regions\/([A-Za-z0-9_-]{43})\.js$/.exec(url);
    if (!name) {
      throw Error('Invalid publication module target for ' + source);
    }
    const file = url.slice(1);
    const digest = Buffer.from(inventoried(file, source), 'hex').toString('base64url');
    if (name[1] !== digest) throw Error(source + ' names a module with a different digest: ' + url);
    checked(file);
    const integrity = 'sha256-' + digest;
    modules.set(url, integrity);
    return integrity;
  };
  const {continuation, templates = {}, patterns = {}, shared_url: sharedURL, press, entries} = result.regions ?? {};
  const templateURLs = new Set(Object.values(templates));
  const shell = result.regions?.client_shell === true;
  const single = result.regions?.single_session === true;
  const checkPaths = source => {
    const opened = continuationPaths(source);
    for (const route of new Set([...opened.keys(), ...Object.keys(templates)])) {
      if (!opened.has(route) || templates[route] !== '/' + opened.get(route)) {
        throw Error('The region continuation opens ' + route + ' with another template than the envelope records');
      }
    }
  };
  if (result.regions) {
    if (!single) moduleTarget(continuation, 'The region continuation');
    for (const url of templateURLs) moduleTarget(url, 'A region template');
    if (shell) {
      if (!result.regions.data || sharedURL || press || !policies.has('index.html')) {
        throw Error('Invalid shared client shell');
      }
    } else if (!single) checkPaths(checked(continuation.slice(1)).toString('utf8'));
  }

  const exact = new Map(), decoded = new Map(), redirects = new Map(), paths = new Map(), shapes = [];
  const servedBy = new Map();
  let missing = {document: '404.html', status: 404};
  for (const row of rows) {
    if (row.document || !row.redirect) inventoried(row.document, 'A route document');
    if (!row.redirect) {
      if (!servedBy.has(row.document)) servedBy.set(row.document, []);
      servedBy.get(row.document).push(row);
    }
    if (row.notfound) missing = {...row, status: row.status ?? 404};
    else if (row.url) {
      const url = canonical(row.url);
      exact.set(url, row);
      const end = url.indexOf('?');
      const key = pathKey(decodedPath(end === -1 ? url : url.slice(0, end)));
      if (key === null) throw Error('A concrete route has an invalid encoded path: ' + url);
      // Only its exact spelling reaches a row whose query the codec would refuse.
      const query = queryKey(end === -1 ? '' : url.slice(end + 1));
      if (!decoded.has(key)) decoded.set(key, new Map());
      if (query !== null) decoded.get(key).set(query, row);
      if (row.head_path) paths.set(key, row);
    } else {
      const path = canonical(row.pattern);
      if (row.redirect && !path.includes('/:')) {
        if (path !== canonical(row.redirect)) redirects.set(path, row);
        continue;
      }
      const parts = patternShape(path);
      const key = JSON.stringify(parts);
      if (!parts.includes(null) && !paths.has(key)) paths.set(key, row);
      shapes.push([parts, row.redirect ? {...row, pattern: path} : row]);
    }
  }
  if (routed) inventoried(missing.document, 'The notfound document');
  for (const file of Object.keys(entries ?? {})) {
    if (!policies.has(file)) throw Error('Missing recorded policy for ' + file);
  }

  for (const file of names) {
    if (!HTML.test(file) || gamePage(file)) continue;
    const all = [...pageScripts(checked(file).toString('utf8'))];
    const scripts = all.filter(({linked}) => !linked);
    const policy = policies.get(file);
    const maps = scripts.filter(({type}) => type === 'importmap');
    const source = 'The import map for ' + file;
    if (maps.length > 1) throw Error(source + ' must appear once');
    if (!views && maps[0]?.inHead && (plain.has(file) || reader && !splitReader)) {
      if (!validSiteMap(JSON.parse(maps[0].body))) throw Error(source + ' conflicts with reserved route modules');
      maps.pop();
    }
    const sharedBoot = scripts.some(({regionBoot}) => regionBoot);
    if (!policy && (sharedBoot || maps.length || reader && all.length || head && all.some(s => s.inHead))) {
      throw Error('Missing recorded policy for ' + file);
    }
    if (policy) {
      const recorded = new Set(policy.split('; ')[0].match(/'sha256-[^']+'/g));
      const expected = new Set(scripts.map(({body}) => "'sha256-" + createHash('sha256').update(body).digest('base64') + "'"));
      if (recorded.size !== expected.size || [...expected].some(hash => !recorded.has(hash))) {
        throw Error('Invalid recorded policy for ' + file + ': its inline hashes differ');
      }
      if (views) {
        if (maps.length !== 1 || sharedBoot || loadsBlobs(policy)) throw Error('Invalid server-driven page policy for ' + file);
        continue;
      }
      if (plain.has(file)) {
        if (maps.length || sharedBoot || loadsBlobs(policy) || entries?.[file]) throw Error('Invalid page policy for ' + file);
        continue;
      }
      if (reader && !splitReader) {
        if (maps.length || sharedBoot || loadsBlobs(policy)) throw Error('Invalid standalone reader policy');
        continue;
      }
      if (maps.length !== 1) throw Error(source + ' must appear once');
      const {imports, integrity, ...other} = JSON.parse(maps[0].body);
      const {'regions/': prefix, 'regions/url': url, 'regions/app': app, ...site} = imports ?? {};
      if (app !== undefined) {
        if (!result.regions?.data || typeof app !== 'string'
            || !/^\/(?:assets\/app\.[a-f0-9]{12}(?:\/m0)?|exact-app-modules\/[a-f0-9]{12}\/index)\.mjs$/.test(app)) {
          throw Error(source + ' has an invalid app module');
        }
        inventoried(app.slice(1), source);
      }
      if (prefix !== '/regions/' || (maps[0].inHead && head
          ? !validSiteMap({...other, imports: site})
          : Object.keys(other).length || Object.keys(site).length)) {
        throw Error(source + ' has unsupported entries');
      }
      if (url !== (sharedURL ?? undefined)
          || loadsBlobs(policy) !== (single || !!sharedURL) || sharedBoot && !sharedURL) {
        throw Error('Invalid recorded policy for ' + file + ': blob: must match the verified shared URL module');
      }
      const entry = entries?.[file];
      // A single session verifies the boot, or loads its siblings directly.
      if (single) {
        const paths = Object.keys(integrity ?? {});
        if (!entry?.single_session || !templateURLs.has(entry.template) || templates[entry.route] !== entry.template || !paths.length
            || (entry.boot ? paths.length !== 1 || paths[0] !== entry.boot
              : [...templateURLs].some(path => path !== entry.template && !paths.includes(path)))) {
          throw Error(source + ' has invalid single-session dependencies');
        }
        for (const path of paths) {
          const digest = moduleTarget(path, source).slice('sha256-'.length);
          if (integrity[path] !== 'sha256-' + Buffer.from(digest, 'base64url').toString('base64')) {
            throw Error(source + ' has different integrity for ' + path);
          }
        }
        continue;
      }
      const required = new Set([continuation]);
      if (!templateURLs.has(entry?.template) || typeof entry.press !== 'boolean') {
        throw Error(source + ' has no recorded shell dependencies');
      }
      // A boot opens its press loader through the address its script declares first.
      const loaders = scripts.map(({body}) => declaredModule(body, 'regionPress')).filter(path => path !== undefined);
      if (loaders.length !== +entry.press || loaders.some(path => !path || path !== press)) {
        throw Error('The region boot of ' + file + ' opens another press loader than the envelope records');
      }
      // The loader opens the template of the route that the table serves this document for.
      if (!Object.hasOwn(templates, entry.route) || templates[entry.route] !== entry.template
          || typeof patterns[entry.route] !== 'string') {
        throw Error(source + ' names a template other than its route\'s');
      }
      if (shell) {
        const boots = scripts.filter(({body}) => body.startsWith('{const regionContinuation='));
        if (boots.length !== 1 || openedContinuation(boots[0].body.slice(1), file) !== continuation) {
          throw Error('Invalid shared client shell for ' + file);
        }
        const {body} = boots[0];
        checkPaths(body.slice(body.indexOf(';') + 1));
      }
      // The root document serves every pattern. A page head or an entry has a document of its own.
      if (shell && file === 'index.html') {
        if (patterns[entry.route] !== '/') throw Error('Invalid shared client shell for ' + file);
        const expected = new Set(Object.entries(patterns).map(([name, pattern]) => {
          if (!Object.hasOwn(templates, name)) throw Error('Missing client shell template for ' + name);
          return pattern;
        }));
        for (const row of servedBy.get(file) ?? []) {
          if (!expected.delete(row.notfound ? '' : row.pattern)) {
            throw Error('The route table names a different client shell pattern');
          }
        }
        if (expected.size) throw Error('The route table omits a client shell pattern');
      } else for (const row of servedBy.get(file) ?? []) {
        if (!servesPattern(row, patterns[entry.route], shapes)) {
          throw Error('The route table serves ' + file + ' for a route other than ' + entry.route);
        }
      }
      if (sharedURL) {
        required.add(sharedURL).add(entry.template);
        if (entry.press) required.add(press);
      } else {
        for (const template of templateURLs) required.add(template);
        if (press) required.add(press);
      }
      for (const url of required) {
        if (!integrity || !Object.hasOwn(integrity, url)) throw Error(source + ' omits integrity for ' + url);
        if (integrity[url] !== moduleTarget(url, source)) {
          throw Error(source + ' has different integrity for ' + url);
        }
      }
      for (const url of Object.keys(integrity)) {
        if (!required.has(url)) throw Error(source + ' names unexpected integrity for ' + url);
      }
    }
  }
  // The shared modules open the continuation they declare, which must be the one recorded here.
  for (const [url, module] of [[press, 'The press loader'], [sharedURL, 'The shared URL module']]) {
    if (url == null) continue;
    moduleTarget(url, module);
    if (openedContinuation(checked(url.slice(1)).toString('utf8'), module) !== continuation) {
      throw Error(module + ' opens another continuation than the envelope records');
    }
  }

  const headers = previewOrigin === undefined ? policies : previewPolicies(result, policies, previewOrigin);
  return async target => {
    if (!target?.startsWith('/') || target.startsWith('//')) return {status: 404};
    // A static redirect can retire a spelling that no route may capture.
    const raw = target.split(/[?#]/, 1)[0];
    const redirect = redirects.size && redirects.get(escapePath(raw));
    if (redirect) {
      const {search} = new URL(target, 'http://exact.invalid');
      return {status: redirect.status ?? 308, redirect: canonical(redirect.redirect) + search};
    }
    // Inspect the request before URL parsing can remove dot segments.
    const parts = decodedPath(raw);
    if (!parts) return {status: 404};
    const {pathname, search} = new URL(target, 'http://exact.invalid');
    const location = canonical(pathname + search);
    const path = location.split('?', 1)[0];
    const key = pathKey(parts);
    const query = queryKey(location.slice(path.length + 1));
    let row = exact.get(location) ?? decoded.get(key)?.get(query) ?? paths.get(key);
    if (!row && webRequestURL(target)) {
      const local = decodeURIComponent(pathname).slice(1);
      const file = routed || files.has(local) ? local : (local && local.replace(/\/$/, '') + '/') + 'index.html';
      // Beside pages with a policy, one without it would run any script on their origin.
      const refused = policies.size > 0 && gamePage(file);
      if (files.has(file) && (!routed || !HTML.test(file)) && !refused) row = {document: file, status: statuses.get(file)};
    }
    if (!row && (path === '/' || !path.endsWith('/'))) row = selectRow(shapes, parts);
    row ??= missing;
    const status = row.status ?? 200;
    if (row.redirect) {
      const source = segments(row.pattern);
      const names = new Map(row.param_map?.split(',').map(pair => pair.split('=')));
      const target = [];
      for (const part of segments(row.redirect)) {
        if (!part.startsWith(':')) {
          target.push(part);
          continue;
        }
        const value = parts[source.indexOf(':' + names.get(part.slice(1)))];
        if (value === undefined) return {status: 404};
        target.push(enc(value, b => !/[A-Za-z0-9._~-]/.test(String.fromCharCode(b))));
      }
      return {status: row.status ?? 308, redirect: canonical('/' + target.join('/')) + search};
    }
    const {document: file} = row;
    if (!files.has(file)) {
      if (row === missing) return {status: 404};
      throw Error('Missing publication file ' + file);
    }
    const localPath = resolve(root, file);
    if (await realpath(localPath) !== localPath) throw Error('Invalid publication file ' + file);
    const body = await readFile(localPath);
    if (sha256(body) !== files.get(file)) throw Error('Publication file has changed: ' + file);
    return {status, found: {route: '/' + file, body, hash: Buffer.from(files.get(file), 'hex'), policy: headers.get(file), permissions: HTML.test(file) ? permissions : undefined}};
  };
}
