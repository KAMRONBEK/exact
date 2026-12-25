export function implementation(context, host = globalThis) {
  let opening, access, closes = 0, notes = [], missed = 0;
  // The inputs the app wants, also while they open.
  const lines = new Map();
  function add(id, key, velocity, down, clockMs) {
    if (notes.length < 512)
      notes.push({input: id, channel: (key >> 7) + 1, note: key & 127, velocity, down, clockMs});
    else missed++;
  }
  function hear({input: {id}, held}, {data: [status, note, velocity], timeStamp}) {
    const kind = status >> 4;
    if (kind !== 8 && kind !== 9) return;
    const down = kind === 9 && velocity > 0, key = (status & 15) << 7 | note;
    if (down) held.add(key);
    else held.delete(key);
    add(id, key, velocity, down, timeStamp);
  }
  function disconnectInput({id}) {
    const {input, held} = lines.get(id) ?? {};
    if (!input) return;
    lines.delete(id);
    input.onmidimessage = null;
    void input.close();
    for (const key of held) add(id, key, 0, false, host.performance.now());
  }
  function closeMidi() {
    for (const id of lines.keys()) disconnectInput({id});
    if (access) access.onstatechange = null;
    opening = access = null;
    closes++;
    notes = [];
    missed = 0;
  }
  const present = () => [...access?.inputs.values() ?? []].filter(input => input.state === "connected");
  return {
    async openMidi() {
      if (!host.navigator?.requestMIDIAccess) return "unavailable";
      const asked = opening ??= host.navigator.requestMIDIAccess(), before = closes;
      let got, answer = "granted";
      try { got = await asked; } catch ({name}) {
        answer = ["NotAllowedError", "SecurityError"].includes(name) ? "denied" : "unavailable";
      }
      if (closes !== before) throw Error("MIDI was closed");
      if (got) {
        access = got;
        access.onstatechange = ({port}) => {
          if (port.type === "input" && port.state === "disconnected") disconnectInput(port);
        };
      } else if (opening === asked) opening = null; // The app can ask again.
      return answer;
    },
    async connectInput({id}, {signal} = {}) {
      const input = present().find(input => input.id === id);
      if (!input) return false;
      let line = lines.get(id);
      if (!line) lines.set(id, line = {input, held: new Set(), asking: 0, opened: input.open()});
      line.asking++;
      try { await line.opened; } catch {
        // Another program can hold the device for itself.
        if (lines.get(id) === line) lines.delete(id);
      }
      line.asking--;
      // A disconnect or a close may have come first.
      if (lines.get(id) !== line) return false;
      if (signal?.aborted) {
        // Another call for this input keeps it.
        if (!line.ready && !line.asking) disconnectInput({id});
        return false;
      }
      line.ready = true;
      input.onmidimessage = event => hear(line, event);
      return true;
    },
    disconnectInput,
    readMidi() {
      const read = {
        inputs: present().map(({id, name}) => ({id, name: name ?? "", connected: Boolean(lines.get(id)?.ready)})),
        notes, missed,
      };
      notes = [];
      missed = 0;
      return read;
    },
    closeMidi,
    destroy: closeMidi,
  };
}
