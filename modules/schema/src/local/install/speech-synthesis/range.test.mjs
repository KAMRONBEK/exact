import assert from "node:assert/strict";
import test from "node:test";
import {implementation} from "./index.mjs";

async function readAlong(seed) {
  let current;
  let cancels = 0;
  const reader = implementation({}, {
    SpeechSynthesisUtterance: class { constructor(text) { this.text = text; } },
    speechSynthesis: {
      speak(u) { current = u; },
      cancel() { cancels++; current.onerror(); },
    },
  });
  reader.cancelSpeech();
  assert.equal(cancels, 0);
  const stream = reader.speechSynthesisState();
  const take = async () => (await stream.next()).value;
  const idle = {utterance: "", charIndex: 0, charLength: 0};
  assert.deepEqual(await take(), idle);
  const tea = reader.speak({text: "🍵を飲む", lang: "ja-JP"});
  const first = current;
  assert.equal(first.lang, "ja-JP");
  first.onboundary({charIndex: seed === "code point offset" ? 1 : 2, charLength: 1});
  const mark = await take();
  assert.equal(mark.utterance, tea.id);
  assert.equal(first.text.slice(mark.charIndex, mark.charIndex + mark.charLength), "を");

  first.onboundary({charIndex: 4, charLength: 1});
  assert.deepEqual(await take(), {utterance: tea.id, charIndex: 4, charLength: 1});

  const next = reader.speak({text: "本を読む", lang: "ja-JP"});
  assert.notEqual(next.id, tea.id);
  assert.deepEqual(await take(), {...idle, utterance: next.id});
  current.onboundary({charIndex: 0, charLength: 1});
  first.onboundary({charIndex: 3, charLength: 1});
  if (seed === "wrong completion") first.onend = current.onend;
  first.onend();
  first.onerror();
  current.onboundary({charIndex: 3, charLength: 2});
  current.onboundary({charIndex: 2, charLength: 0});
  assert.deepEqual(await take(), {utterance: next.id, charIndex: 0, charLength: 1});
  current.onend();
  current.onboundary({charIndex: 1, charLength: 1});
  assert.deepEqual(await take(), idle);

  reader.cancelSpeech();
  assert.equal(cancels, 1);
  reader.speak({text: "🍵", lang: "ja-JP"});
  current.onboundary({charIndex: 0, charLength: 1});
  assert.equal((await take()).charLength, 0);
  reader.cancelSpeech();
  assert.equal(cancels, 2);
  current.onboundary({charIndex: 0, charLength: 2});
  assert.deepEqual(await take(), idle);
  const pending = stream.next();
  reader.destroy();
  assert.equal((await pending).done, true);
}

test("only the speaking utterance can move or clear a UTF-16 mark", async () => {
  await readAlong();
  await assert.rejects(readAlong("code point offset"), {code: "ERR_ASSERTION"});
  await assert.rejects(readAlong("wrong completion"), {code: "ERR_ASSERTION"});
});
