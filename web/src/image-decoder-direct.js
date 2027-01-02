// Each picture borrows a fresh instance. A trap cannot poison the next read.
let compiled;
async function decode(bytes, box) {
  const module = await (compiled ??= load().catch(error => {
    compiled = undefined;
    throw error;
  }));
  const {instance, exports} = inspectWasmModule(module);
  const core = instance.exports;
  if (!exports.some(e => e.function && e.name === "decodeImage" && e.digest === "IMAGE_DIGEST")) {
    throw Error("The image decoder has the wrong signature");
  }
  // Three 16-byte direct arguments, one view and the borrowed file.
  const args = core.exact_alloc(64 + bytes.length) >>> 0;
  if (!args) throw Error("No memory for the encoded picture");
  const input = new DataView(core.memory.buffer, args, 48);
  input.setUint32(0, args + 64, true);
  input.setUint32(4, bytes.length, true);
  input.setFloat64(16, box.width, true);
  input.setFloat64(32, box.height, true);
  new Uint8Array(core.memory.buffer, args + 64, bytes.length).set(bytes);
  const status = core.exact_function_decodeImage(args, args + 48);
  if (status) throw Error("The image decoder failed with code " + status);
  const memory = core.memory.buffer;
  const result = new DataView(memory, args + 48, 16);
  const start = result.getUint32(8, true), length = result.getUint32(12, true);
  if (!length) return null;
  const header = new DataView(memory, start, length);
  const across = header.getUint32(0, true);
  if (!across) throw Error(new TextDecoder().decode(new Uint8Array(memory, start + 4, length - 4)));
  const down = header.getUint32(4, true);
  const width = header.getUint32(8, true), height = header.getUint32(12, true);
  const data = new Uint8ClampedArray(memory, start + 16, length - 16);
  return {width, height, natural: {width: across, height: down}, data};
}
