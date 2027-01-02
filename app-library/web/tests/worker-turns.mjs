// Dispatch a real turn, then cancel a reader before the worker can reply.
import assert from 'node:assert/strict';
import {readFileSync, readdirSync} from 'node:fs';
import {pathToFileURL} from 'node:url';
const assets = readdirSync('.');
const asset = name => pathToFileURL(assets.find(f => f.startsWith(name + '.')));
const {start} = await import(asset('exact-library'));
const {Writer, Reader} = await import(asset('exact-services'));
const {EVENT_CALL} = await import(asset('exact-abi'));
const compiled = await WebAssembly.compile(readFileSync(assets.find(f => f.endsWith('.wasm'))));
const expected = ['local/feed.ticks', 'local/feed.count'];
const session = start({expected, compiled, url: asset('exact-turn')});
const args = new Writer();
args.list(0);
const ask = name => session.ask('local/feed.' + name, args.buf.slice(0, args.length));
const stream = async () => (await ask('ticks')).readable.getReader();
const number = bytes => new Reader(bytes).readValue();

let afterPost, tick;
globalThis.setInterval = callback => { tick = callback; };
globalThis.clearInterval = () => { tick = undefined; };
const send = Worker.prototype.postMessage;
Worker.prototype.postMessage = function (message, ...rest) {
  const count = message.records && number(message.records).some(
    ([kind, , name]) => kind === EVENT_CALL && name === 'local/feed.count');
  send.call(this, message, ...rest);
  if (count) afterPost();
};

try {
  afterPost = () => { for (let i = 0; i < 61; ++i) tick?.(); };
  assert.equal(number(await ask('count')), 1);
  const kept = await stream();
  for (let n = 2; n <= 301; ++n) {
    const dropped = await stream();
    afterPost = () => dropped.cancel();
    const [answer, sample] = await Promise.all([ask('count'), kept.read()]);
    assert.equal(number(answer), n);
    assert.equal(number(sample.value.bytes), n);
  }
  afterPost = () => session.close();
  const closed = {kind: 'unavailable', message: 'the session closed'};
  await Promise.all([assert.rejects(kept.read(), closed), assert.rejects(ask('count'), closed)]);
} finally {
  session.close();
}
