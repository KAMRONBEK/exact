const store = 'exact-offline', own = location.href;
const listed = Array.isArray(table) ? table : Object.entries(table ?? {}).map(([url, document]) => ({url, document}));
// A literal path precedes a pattern with a parameter, as on the publication server.
const rows = listed.filter(row => !row.notfound && !(row.document && row.redirect)).map(row => ({...row, at: row.url ?? row.pattern}))
  .sort((a, b) => a.at.includes('/:') - b.at.includes('/:'));
const address = file => '/' + file.split('/').map(encodeURIComponent).join('/');
const key = file => new URL(address(file) + '?' + files[file], own).href;

// The document of a route. A redirect has none, so it goes to the server.
function page(location, parts) {
  const exact = rows.find(row => row.url && canonical(row.url) === canonical(location));
  const row = exact ?? rows.find(row => (row.pattern || row.head_path) && matchesShape(patternShape(row.at), parts));
  // A site with one route has no table. A document's path is then its directory.
  return row?.document ?? [...parts, 'index.html'].join('/');
}

async function keep(cache, file) {
  if (await cache.match(key(file))) return;
  // A server can offer a page only at its route, or only under its file name.
  const row = rows.find(row => row.document === file), route = row ? row.at : address(file).replace(/\/index\.html$/, '') || '/';
  const integrity = 'sha256-' + btoa(String.fromCharCode(...files[file]/*preview{*/.slice(0, 64)/*}else{*//*}preview*/.match(/../g).map(byte => parseInt(byte, 16))));
  for (const [i, wait] of [0, 0, 1000, 2000].entries()) {
    await new Promise(done => setTimeout(done, wait));
    const answer = await fetch(i % 2 ? address(file) : route, {cache: i/*preview{*/ || file.endsWith('.html')/*}else{*//*}preview*/ ? 'reload' : 'default', integrity}).catch(() => null);
    if (answer) return cache.put(key(file), new Response(answer.body, answer));
  }
  throw Error(route + ' did not arrive, or not as the build wrote it');
}

addEventListener('install', event => event.waitUntil((async () => {
/*later{*/  const deferred = new Set(later);
/*}else{*//*}later*/  const cache = await caches.open(store), left = Object.keys(files)/*later{*/.filter(file => !deferred.has(file))/*}else{*//*}later*/, failed = [];
/*later{*/  // A module's directory changes when any of its files changes. Look up the
  // first stored copy with the same file name and digest across directories.
  const nameAndDigest = url => url.slice(url.lastIndexOf('/'));
  const held = new Set(), copies = new Map();
  for (const {url} of await cache.keys()) {
    held.add(url);
    const id = nameAndDigest(url);
    if (!copies.has(id)) copies.set(id, url);
  }
  for (const file of later) {
    const url = key(file);
    if (held.has(url)) continue;
    const earlier = copies.get(nameAndDigest(url));
    if (earlier) await cache.put(url, await cache.match(earlier)).catch(() => {});
  }
/*}else{*//*}later*/  await Promise.all([1, 2, 3, 4].map(async () => {
    while (left.length) await keep(cache, left.shift()).catch(error => failed.push(error) && console.error('Not stored for use offline: ' + error.message));
  }));
  if (failed.length) throw failed[0];
})()));

// Takes over the page of the first visit. With `waitUntil`, Firefox can lose the worker if it quits meanwhile.
addEventListener('activate', () => clients.claim());

/*later{*/// Keeps a file of `later`, if it is the one that the build wrote. The page reads its own copy meanwhile.
async function hold(answer, file) {
  try {
    const bytes = await answer.arrayBuffer(), digest = new Uint8Array(await crypto.subtle.digest('SHA-256', bytes));
    if (Array.from(digest, byte => byte.toString(16).padStart(2, '0')).join('') !== files[file]/*preview{*/.slice(0, 64)/*}else{*//*}preview*/) throw Error('it is not as the build wrote it');
    if (await caches.has(store)) await (await caches.open(store)).put(key(file), new Response(bytes, answer));
  } catch (error) {
    console.error('Not stored for use offline: ' + address(file) + ': ' + error.message);
  }
}

// The bytes of each file that a page has read in parts, as `[start, bytes]`, and the spans that they fill.
const partial = new Map();

// Hands a part on as fast as the page reads it: a browser asks for a whole film to learn its length, and reads the
// rest only when it plays. The file is held once all of its bytes have come, whatever parts brought them.
function collect(answer, file) {
  const [, from, to, size] = /^bytes (\d+)-(\d+)\/(\d+)$/.exec(answer.headers.get('content-range')) ?? [];
  if (!size || /no-store/i.test(answer.headers.get('cache-control'))) return answer;
  if (partial.get(file)?.size !== +size) partial.set(file, {size: +size, chunks: [], spans: []});
  const all = partial.get(file);
  let at = +from, reader = answer.body.getReader();
  const body = new ReadableStream({
    async pull(stream) {
      const {done, value} = await reader.read().catch(async error => {
        // A connection that ends after the file was stored does not stop the player.
        const stored = await caches.match(key(file), {cacheName: store});
        if (!stored) throw error;
        reader = (await stored.blob()).slice(at, +to + 1).stream().getReader();
        return reader.read();
      });
      if (done) return stream.close();
      const start = at, end = at += value.length;
      stream.enqueue(value);
      // A seek can overlap several earlier reads. Copy just the gaps so a
      // one-byte extension does not keep the entire response buffer alive.
      let next = start;
      function save(until) {
        const whole = next === start && until === end && value.buffer.byteLength === value.length;
        all.chunks.push([next, whole ? value : value.slice(next - start, until - start)]);
      }
      for (const [left, right] of all.spans) {
        if (left <= start && end <= right) return;
        if (left >= end) break;
        if (left > next) save(left);
        next = Math.max(next, right);
        if (next >= end) break;
      }
      if (next < end) save(end);
      all.spans = [...all.spans, [start, end]].sort(([a], [b]) => a - b).reduce((spans, [from, to]) => {
        const last = spans.at(-1);
        if (last?.[1] >= from) last[1] = Math.max(last[1], to);
        else spans.push([from, to]);
        return spans;
      }, []);
      if (all.spans[0][0] || all.spans[0][1] < all.size) return;
      partial.delete(file);
      const bytes = all.chunks.sort(([a], [b]) => a - b).map(([, value]) => value);
      const headers = new Headers(answer.headers);
      headers.delete('content-range');
      headers.set('content-length', size);
      // The worker stays awake while its answer is open.
      await hold(new Response(new Blob(bytes), {headers}), file);
    },
    cancel: why => reader.cancel(why),
  }, {highWaterMark: 0});
  return new Response(body, answer);
}

/*}else{*//*}later*/// The part of a stored file that a server would answer with (RFC 9110, section 14.2). WebKit plays media only from a part.
async function part(stored, range) {
  const [, from, to] = /^bytes=(\d*)-(\d*)$/.exec(range) ?? [];
  if (!from && !to || from && to && +to < +from) return stored;
  const bytes = await stored.blob(), {size} = bytes;
  const start = from ? +from : Math.max(0, size - to), end = from && to ? Math.min(to, size - 1) : size - 1;
  if (start >= size) return new Response(null, {status: 416, headers: {'content-range': `bytes */${size}`}});
  const headers = {'content-range': `bytes ${start}-${end}/${size}`, 'content-length': end - start + 1}, type = stored.headers.get('content-type');
  if (type) headers['content-type'] = type;
  return new Response(bytes.slice(start, end + 1), {status: 206, headers});
}

async function answer(request, file/*later{*/, event/*}else{*//*}later*/) {
  const read = url => caches.match(url, {cacheName: store}), stored = await read(key(file));
  const range = request.headers.get('range'), removed = request.mode === 'navigate' && await read(own);
  const give = () => range ? part(stored, range) : stored;
  if (stored && !removed && request.cache !== 'no-store') return give();
  const fresh = await fetch(request).catch(error => stored ? give() : Promise.reject(error));
/*later{*/  if (!stored && fresh.status === 200) event.waitUntil(hold(fresh.clone(), file));
  if (!stored && fresh.status === 206 && request.cache !== 'no-store') return collect(fresh, file);
/*}else{*//*}later*/  if (removed && fresh !== stored) await registration.unregister().then(() => caches.delete(store));
  return fresh;
}

// Once the site no longer publishes this worker, the next page load comes from the server. While it publishes this
// very version, only this version's files are needed.
async function check() {
  const found = await fetch(own, {cache: 'no-cache'}).catch(() => null);
  if (!found || !await caches.has(store)) return;
  const gone = [404, 410].includes(found.status) || found.ok && /html/.test(found.headers.get('content-type'));
  const cache = await caches.open(store), current = new Set(Object.keys(files).map(key));
  if (gone) return cache.put(own, new Response());
  if (!(await found.text()).includes(JSON.stringify(files))) return;
  for (const {url} of await cache.keys()) if (!current.has(url)) await cache.delete(url);
}

addEventListener('fetch', event => {
  const {request} = event, url = new URL(request.url), visits = request.mode === 'navigate';
  const path = url.pathname.replace(/(.)\/$/, '$1'), parts = decodedPath(path);
  if (request.method !== 'GET' || url.origin !== location.origin || !parts) return;
  const file = [visits && page(path + url.search, parts), parts.join('/')].find(file => Object.hasOwn(files, file));
  const given = file && answer(request, file/*later{*/, event/*}else{*//*}later*/);
  if (given) event.respondWith(given);
  if (visits) event.waitUntil(Promise.resolve(given).then(check, () => {}));
});
