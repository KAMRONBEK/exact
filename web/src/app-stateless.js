// The blob inherits the document policy. Capture the one reply channel and remove worker
// authority before importing anything from the app, including package initializers.
function start() {
  const reply = postMessage.bind(self);
  addEventListener('message', async ({data: [url, name, args, clock, random]}) => {
    try {
      const keep = new Set(`globalThis undefined NaN Infinity TEMPORARY PERSISTENT Object Boolean Symbol Error
        AggregateError EvalError RangeError ReferenceError SyntaxError TypeError URIError Number BigInt
        Math Date String RegExp Array Int8Array Uint8Array Uint8ClampedArray Int16Array Uint16Array
        Int32Array Uint32Array BigInt64Array BigUint64Array Float32Array Float64Array Map Set WeakMap
        WeakSet ArrayBuffer DataView JSON Promise Reflect Proxy Intl parseFloat parseInt isFinite isNaN
        decodeURI decodeURIComponent encodeURI encodeURIComponent TextEncoder TextDecoder URL
        URLSearchParams atob btoa structuredClone queueMicrotask console`.split(/\s+/));
      const root = globalThis;
      const constructors = [(()=>{}).constructor, (async()=>{}).constructor, (function*(){}).constructor, (async function*(){}).constructor];
      for (const ctor of constructors) Object.defineProperty(ctor.prototype, 'constructor', {value: undefined});
      const entropy = random ? Object.freeze({
        randomUUID: crypto.randomUUID?.bind(crypto),
        getRandomValues: crypto.getRandomValues.bind(crypto)
      }) : undefined;
      if (!random) delete Math.random;
      if (!clock) root.Date = Object.freeze({parse: Date.parse, UTC: Date.UTC});
      delete URL.createObjectURL;
      delete URL.revokeObjectURL;
      for (let scope = root; scope && scope !== Object.prototype; scope = Object.getPrototypeOf(scope)) {
        for (const key of Object.getOwnPropertyNames(scope)) {
          if (!keep.has(key) && !Reflect.deleteProperty(scope, key)) throw Error('Cannot isolate ' + key);
        }
      }
      if (random) root.crypto = entropy;
      // Freezing an inherited data property also blocks assignment on the instance.
      // Keep ordinary overrides such as error.name and array.toString writable.
      const define = Object.defineProperty;
      function allowOverrides(proto) {
        for (const key of Object.getOwnPropertyNames(proto)) {
          const descriptor = Object.getOwnPropertyDescriptor(proto, key);
          if (!descriptor.writable || !descriptor.configurable || key === 'constructor') continue;
          define(proto, key, {
            get() { return descriptor.value; },
            set(value) { define(this, key, {value, writable: true, configurable: true, enumerable: true}); }
          });
        }
      }
      for (const value of [...constructors, ...Array.from(keep, key => root[key])]) {
        if (value && value !== root) {
          const proto = value.prototype;
          if (proto) {
            allowOverrides(proto);
            Object.freeze(proto);
          }
          Object.freeze(value);
        }
      }
      const source = await import(url);
      reply([true, await source[name](...args)]);
    } catch (error) {
      let message;
      try { message = String(error); } catch { message = 'module failure'; }
      reply([false, message, $appCode(error)]);
    }
  }, {once: true});
}

function call(file, name, args, clock, random) {
  return new Promise((resolve, reject) => {
    const url = URL.createObjectURL(new Blob([$appCode.toString(), '(', start.toString(), ')()'], {type: 'text/javascript'}));
    let worker;
    function finish(ok, result, code) {
      clearTimeout(deadline);
      worker?.terminate();
      URL.revokeObjectURL(url);
      if (ok) resolve(result);
      else reject(Object.assign(Error(result), {code}));
    }
    // The first call also downloads and initializes both modules.
    const deadline = setTimeout(() => finish(false, 'Source timed out'), 30000);
    try {
      worker = new Worker(url, {type: 'module'});
      worker.onmessage = event => finish(...event.data);
      worker.onerror = event => finish(false, event.message);
      worker.postMessage([new URL(file, import.meta.url).href, name, args, clock, random]);
    } catch (error) {
      finish(false, error);
    }
  });
}
