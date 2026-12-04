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

test('a url or absolute-url record whose data is bytes is written as its URL', async () => {
  for (const recordType of ['url', 'absolute-url']) {
    const { impl, written } = standIn();
    const answer = await impl.write({ message: { records: [{ recordType, data: { base64: b64('https://example.com/a') } }] } }, { request: 1 });
    expect(answer).toEqual({ serialNumber: '' });
    expect(written[0][0].data).toBe('https://example.com/a');
  }
});

test('a mime, unknown or external record whose data is a string is written as its UTF-8', async () => {
  for (const recordType of ['mime', 'unknown', 'example.com:thing']) {
    const { impl, written } = standIn();
    const answer = await impl.write({ message: { records: [{ recordType, mediaType: 'text/plain', data: 'héllo' }] } }, { request: 1 });
    expect(answer).toEqual({ serialNumber: '' });
    expect(isBytes(written[0][0].data)).toBe(true);
    expect(text(written[0][0].data)).toBe('héllo');
  }
});

test('a record read back from ndefRecords writes as it was read', async () => {
  const { impl, written } = standIn();
  // `ndefRecords` answers a url record's data as the URL's bytes, as on Apple and Android.
  const read = { recordType: 'url', data: { base64: b64('https://example.com/b') } };
  expect(await impl.write({ message: { records: [read, { recordType: 'text', data: 'hi' }] } }, { request: 1 })).toEqual({ serialNumber: '' });
  expect(written[0].map(r => text(r.data))).toEqual(['https://example.com/b', 'hi']);
});
