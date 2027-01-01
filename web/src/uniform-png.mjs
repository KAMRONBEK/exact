function writeChunk(output, view, offset, type, data) {
  view.setUint32(offset, data.length);
  const start = offset + 4;
  for (let i = 0; i < 4; i++) output[start + i] = type.charCodeAt(i);
  output.set(data, start + 4);
  const end = start + 4 + data.length;
  let checksum = -1;
  for (let i = start; i < end; i++) {
    checksum ^= output[i];
    for (let bit = 0; bit < 8; bit++) {
      checksum = (checksum >>> 1) ^ (0xedb88320 & -(checksum & 1));
    }
  }
  view.setUint32(end, ~checksum);
  return end + 4;
}

// Encoding the straight colors directly avoids a Canvas premultiplication round trip.
export async function uniformPng(width, height, rgba) {
  const stride = width * 4;
  const rows = new Uint8Array(height * (stride + 1));
  for (let y = 0; y < height; y++) {
    const start = y * stride;
    rows.set(rgba.subarray(start, start + stride), start + y + 1);
  }
  const stream = new Blob([rows]).stream().pipeThrough(new CompressionStream('deflate'));
  const compressed = new Uint8Array(await new Response(stream).arrayBuffer());

  const header = new Uint8Array(13);
  const dimensions = new DataView(header.buffer);
  dimensions.setUint32(0, width);
  dimensions.setUint32(4, height);
  header.set([8, 6], 8);

  const output = new Uint8Array(8 + header.length + compressed.length + 3 * 12);
  output.set([137, 80, 78, 71, 13, 10, 26, 10]);
  const view = new DataView(output.buffer);
  let offset = writeChunk(output, view, 8, 'IHDR', header);
  offset = writeChunk(output, view, offset, 'IDAT', compressed);
  writeChunk(output, view, offset, 'IEND', new Uint8Array());
  return output;
}
