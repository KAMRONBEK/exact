// The generated module supplies the language adapter and the same batch writer
// used on the page. Only this worker touches the running library's memory.
import { copyWorkOut, inspectWasmModule, instantiateModule, reserve } from './services.mjs';

const BATCH_SIZE = 16;
const VIEW_SIZE = 16;
let state;

function open({module, expected, number}) {
  const adapted = adapt(module);
  const offered = inspectWasmModule(adapted).exports.filter(e => !e.function);
  if (offered.length !== expected.length || expected.some(name => !offered.some(e => e.name === name))) {
    throw Error('the library does not export its declared sources');
  }
  const instance = instantiateModule(adapted, {
    exact: {
      wake(id) {
        if (id === BigInt(number)) postMessage({wake: true});
      },
      read(handle, from, length, into) {
        const bytes = state?.turnViews?.get(handle) ?? state?.kept.get(handle);
        const memory = new Uint8Array(instance.exports.memory.buffer);
        from >>>= 0;
        length >>>= 0;
        into >>>= 0;
        if (!bytes || from + length > bytes.byteLength || into + length > memory.byteLength) return 1;
        memory.set(bytes.subarray(from, from + length), into);
        return 0;
      },
    },
  });
  const host = reserve(instance, 16);
  if (!host) throw Error('the library reserved no memory');
  const memory = instance.exports.memory;
  const view = new DataView(memory.buffer);
  view.setBigUint64(host, BigInt(number), true);
  view.setBigUint64(host + 8, 0n, true);
  const app = instance.exports.exact_open(host);
  if (!app) throw Error('the library could not start');
  postMessage({offered});
  return {app, instance, memory, kept: new Map()};
}

self.onmessage = ({data}) => {
  try {
    if (data.module) {
      state = open(data);
      return;
    }
    if (!state) return;
    state.kept = new Map(data.keep.map(handle => [handle, state.kept.get(handle)]));
    const viewMap = new Map(data.views);
    const result = executeTurn(state, {
      recordsBytes: () => data.records,
      views: data.views,
      viewMap,
    });
    for (const [handle, bytes] of viewMap) state.kept.set(handle, bytes);
    const transfer = result.error ? [] : [result.records.buffer, ...result.views.map(bytes => bytes.buffer)];
    postMessage(result, transfer);
  } catch (error) {
    postMessage({error: error.message});
  }
};
