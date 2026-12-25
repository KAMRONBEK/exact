import assert from "node:assert/strict";
import test from "node:test";
import {implementation} from "./index.mjs";

class Input {
  constructor(id, name) { Object.assign(this, {id, name, type: "input", state: "connected", closed: 0}); }
  async open() { if (this.busy) throw Error("InvalidAccessError"); }
  async close() { this.closed++; }
  play(timeStamp, ...data) { this.onmidimessage?.({data, timeStamp}); }
}

function browser(...inputs) {
  const access = {inputs: new Map(inputs.map(input => [input.id, input]))};
  const host = {performance: {now: () => 5000}, navigator: {requestMIDIAccess: async () => access}};
  return {access, host, unplug(input) {
    input.state = "disconnected";
    access.onstatechange?.({port: input});
  }};
}

test("notes keep the driver's time from two inputs at once", async () => {
  const piano = new Input("p", "Piano"), organ = new Input("o", null);
  const {host} = browser(piano, organ);
  const midi = implementation({}, host), other = implementation({}, host);
  assert.deepEqual(midi.readMidi(), {inputs: [], notes: [], missed: 0});
  assert.equal(await midi.openMidi(), "granted");
  assert.equal(await other.openMidi(), "granted");
  assert.deepEqual(midi.readMidi().inputs, [
    {id: "p", name: "Piano", connected: false}, {id: "o", name: "", connected: false}]);
  assert.deepEqual(await Promise.all(["p", "o", "gone"].map(id => midi.connectInput({id}))), [true, true, false]);
  piano.play(1000.25, 0x95, 60, 64);
  organ.play(900, 0x90, 60, 0);
  piano.play(1100, 0xb0, 64, 127);
  piano.play(1125.5, 0x85, 60, 17);
  const {notes, missed, inputs} = midi.readMidi();
  assert.deepEqual(notes, [
    {input: "p", channel: 6, note: 60, velocity: 64, down: true, clockMs: 1000.25},
    {input: "o", channel: 1, note: 60, velocity: 0, down: false, clockMs: 900},
    {input: "p", channel: 6, note: 60, velocity: 17, down: false, clockMs: 1125.5},
  ]);
  assert.equal(missed, 0);
  assert.ok(inputs.every(input => input.connected));
  assert.deepEqual(midi.readMidi().notes, []);
  assert.deepEqual(other.readMidi().notes, []);
});

test("a held note ends when its input goes away or is disconnected", async () => {
  const piano = new Input("p", "Piano"), organ = new Input("o", "Organ");
  const {access, host, unplug} = browser(piano, organ);
  const midi = implementation({}, host);
  await midi.openMidi();
  await Promise.all(["p", "o"].map(id => midi.connectInput({id})));
  for (const [input, end] of [[piano, () => unplug(piano)], [organ, () => midi.disconnectInput({id: "o"})]]) {
    input.play(4000, 0x90, 60, 64);
    input.play(4001, 0x91, 62, 64);
    input.play(4001, 0x91, 65, 64);
    assert.equal(await midi.connectInput({id: input.id}), true, "a second connect changes nothing");
    input.play(4002, 0x80, 60, 0);
    // An output of the same device can share the id.
    access.onstatechange({port: {id: input.id, type: "output", state: "disconnected"}});
    midi.readMidi();
    end();
    input.play(5001, 0x90, 60, 64);
    assert.deepEqual(midi.readMidi().notes, [62, 65].map(note =>
      ({input: input.id, channel: 2, note, velocity: 0, down: false, clockMs: 5000})));
    assert.equal(input.closed, 1);
  }
  assert.deepEqual(midi.readMidi().inputs, [{id: "o", name: "Organ", connected: false}]);
  assert.equal(await midi.connectInput({id: "p"}), false);
});

test("a cancelled call connects nothing, unless another call asks too", async () => {
  const piano = new Input("p", "Piano");
  const midi = implementation({}, browser(piano).host);
  await midi.openMidi();
  for (const [calls, answers] of [[["cancel"], [false]], [["cancel", "cancel"], [false, false]],
                                  [["cancel", "keep"], [false, true]], [["keep", "cancel"], [true, false]]]) {
    const asked = calls.map(what => {
      const call = new AbortController(), answer = midi.connectInput({id: "p"}, call);
      if (what === "cancel") call.abort();
      return answer;
    });
    assert.deepEqual(await Promise.all(asked), answers);
    piano.play(1, 0x90, 60, 64);
    const {inputs, notes} = midi.readMidi(), kept = calls.includes("keep");
    assert.deepEqual([inputs[0].connected, notes.length], [kept, kept ? 1 : 0]);
    midi.disconnectInput({id: "p"});
    midi.readMidi();
  }
  assert.equal(piano.closed, 4);
});

test("an app that stops reading learns how many notes it missed", async () => {
  const piano = new Input("p", "Piano");
  const midi = implementation({}, browser(piano).host);
  await midi.openMidi();
  await midi.connectInput({id: "p"});
  for (let i = 0; i < 600; i++) piano.play(i, 0x90, 60, 64);
  const {notes, missed} = midi.readMidi();
  assert.deepEqual([notes.length, notes.at(-1).clockMs, missed], [512, 511, 88]);
  piano.play(700, 0x80, 60, 0);
  assert.deepEqual([midi.readMidi().missed, midi.readMidi().notes], [0, []]);
});

test("no MIDI, a refusal and a busy input are answers", async () => {
  assert.equal(await implementation({}, {navigator: {}}).openMidi(), "unavailable");
  for (const [name, answer] of [["NotAllowedError", "denied"], ["SecurityError", "denied"],
    ["NotSupportedError", "unavailable"], ["InvalidStateError", "unavailable"]]) {
    let asked = 0;
    const {host} = browser();
    const grant = host.navigator.requestMIDIAccess;
    host.navigator.requestMIDIAccess = async () => {
      if (asked++) return grant();
      throw Object.assign(Error(name), {name});
    };
    const midi = implementation({}, host);
    assert.deepEqual(await Promise.all([1, 2].map(midi.openMidi)), [answer, answer]);
    assert.equal(await midi.openMidi(), "granted", "the app can ask again");
  }
  const piano = new Input("p", "Piano");
  piano.busy = true;
  const midi = implementation({}, browser(piano).host);
  await midi.openMidi();
  assert.equal(await midi.connectInput({id: "p"}), false);
});

test("closing or disconnecting also ends what the browser still opens", async () => {
  const piano = new Input("p", "Piano");
  const {access, host} = browser(piano);
  const midi = implementation({}, host);
  const asking = midi.openMidi();
  midi.closeMidi();
  await assert.rejects(asking, /closed/);
  await midi.openMidi();
  for (const [i, leave] of [midi.closeMidi, () => midi.disconnectInput({id: "p"})].entries()) {
    const opening = midi.connectInput({id: "p"});
    assert.equal(midi.readMidi().inputs[0].connected, false);
    leave();
    await midi.openMidi();
    assert.equal(await opening, false);
    piano.play(1, 0x90, 60, 64);
    assert.deepEqual(midi.readMidi().notes, []);
    assert.equal(piano.closed, i + 1);
  }
  assert.deepEqual(await Promise.all([1, 2].map(() => midi.connectInput({id: "p"}))), [true, true]);
  piano.play(1, 0x90, 60, 64);
  midi.destroy();
  assert.equal(piano.closed, 3);
  assert.equal(access.onstatechange, null);
  assert.deepEqual(midi.readMidi(), {inputs: [], notes: [], missed: 0});
});
