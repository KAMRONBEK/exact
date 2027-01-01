// The page's part of conversion (LLP 1183.007 L6), fetched with a person's first GLB.
const BYTES = GLB_BYTES, SECONDS = GLB_SECONDS;

/** Converts a GLB and hands the file to `send`, unless `turn` or `session` aborts first. Each has a
 * worker of its own, which ends with it: a module keeps the most memory it has held. */
export async function convert(glb, turn, session, send, startWorker) {
  const end = AbortSignal.any([turn, session]);
  const why = () => Error(turn.aborted ? 'another load or an unload took this place before the model was on the device' : 'session closed; fix: open a new game');
  if (end.aborted) throw why();
  if (glb.byteLength > BYTES) throw Error(`the file has ${glb.byteLength} bytes, and this page takes ${BYTES}; fix: choose a smaller file, or raise \`file_bytes\` under \`glb\` in page.mjs`);
  const url = new URL('./convert-worker.mjs', import.meta.url).href, worker = startWorker ? startWorker(url) : new Worker(url, { type: 'module' });
  const { promise, resolve, reject } = Promise.withResolvers();
  let timer;
  end.addEventListener('abort', () => reject(why()));
  worker.onerror = event => {
    event.preventDefault();
    reject(Error('the model converter did not load; fix: serve convert-worker.mjs beside host.mjs'));
  };
  worker.onmessage = ({ data }) => {
    if (data.ready) timer = setTimeout(reject, SECONDS * 1000, Error(`the model took more than ${SECONDS} s to convert; fix: export a smaller model, or raise \`seconds\` under \`glb\` in page.mjs`));
    else if (data.file) resolve(data.file);
    else reject(Error(data.error));
  };
  worker.postMessage(glb, [glb]);
  try {
    const file = await promise;
    if (end.aborted) throw why();
    return send(file);
  } finally {
    clearTimeout(timer);
    worker.terminate();
  }
}
