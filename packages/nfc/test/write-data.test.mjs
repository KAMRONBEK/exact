// A write's record data as Web NFC takes it (LLP 1133.035 D2): `NDEFRecordInit.data` is a string or bytes on every
// target, and Apple and Android encode either for every record type, but the browser's "create NDEF record" takes a
// `url` or `absolute-url` record's data only as a string and a `mime`, `unknown` or external record's only as bytes
// (https://w3c-cg.github.io/web-nfc/#creating-ndef-record). `NDEFReader` is a stand-in that checks the types as
// Chrome does and keeps what it was given.
import { expect, test } from 'bun:test';
import { implementation } from '../web/index.js';

const STRING = new Set(['url', 'absolute-url']);
const BYTES = new Set(['mime', 'unknown']);
const isBytes = d => d instanceof ArrayBuffer || ArrayBuffer.isView(d);

function standIn() {
  const written = [];
  globalThis.NDEFReader = class {
    async write({ records }) {
      for (const r of records) {
        if (STRING.has(r.recordType) && typeof r.data !== 'string') throw new TypeError(`The data for '${r.recordType}' NDEFRecord must be a String.`);
        if ((BYTES.has(r.recordType) || r.recordType.includes(':')) && !isBytes(r.data)) throw new TypeError(`The data for '${r.recordType}' NDEFRecord must be a BufferSource.`);
      }
      written.push(records);
    }
  };
  return { impl: implementation({ changed() {}, emit() {}, foreground() {} }), written };
}

const b64 = s => btoa(String.fromCharCode(...new TextEncoder().encode(s)));
const text = d => typeof d === 'string' ? d : new TextDecoder().decode(d);

// `ndefRecords` answers a url record's data as the URL's bytes, so this is also a record read back and written again.
test('a url or absolute-url record whose data is bytes is written as its URL', async () => {
  for (const recordType of ['url', 'absolute-url']) {
    const { impl, written } = standIn();
    const records = [{ recordType, data: { base64: b64('https://example.com/a') } }, { recordType: 'text', data: 'hi' }];
    expect(await impl.write({ message: { records } }, { request: 1 })).toEqual({ serialNumber: '' });
    expect(written[0].map(r => r.data)).toEqual(['https://example.com/a', 'hi']);
  }
});

test('a mime, unknown or external record whose data is a string is written as its UTF-8', async () => {
  for (const recordType of ['mime', 'unknown', 'example.com:thing']) {
    const { impl, written } = standIn();
    const answer = await impl.write({ message: { records: [{ recordType, data: 'héllo' }] } }, { request: 1 });
    expect(answer).toEqual({ serialNumber: '' });
    expect(isBytes(written[0][0].data)).toBe(true);
    expect(text(written[0][0].data)).toBe('héllo');
  }
});
