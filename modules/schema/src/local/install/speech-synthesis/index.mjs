export function implementation(context, host = globalThis) {
  const voice = host.speechSynthesis;
  const readers = new Set();
  let active, serial = 0;
  let state = {utterance: "", charIndex: 0, charLength: 0};

  function publish(utterance, charIndex = 0, charLength = 0) {
    if (state.utterance === utterance && state.charIndex === charIndex &&
        state.charLength === charLength) return;
    state = {utterance, charIndex, charLength};
    for (const reader of readers) reader.notify();
  }

  function cancelSpeech() {
    if (!active) return;
    active = null;
    publish("");
    voice.cancel();
  }

  return {
    speak({text, lang}) {
      if (!voice || !text || !lang) throw Error("Speech requires a voice, text and language");
      const u = new host.SpeechSynthesisUtterance(text);
      u.lang = lang;
      const id = String(++serial);
      const splitsPair = i => i < text.length && (text.charCodeAt(i) & 0xfc00) === 0xdc00;
      u.onboundary = ({charIndex: start, charLength: length}) => {
        if (active !== u || !Number.isInteger(start) || !Number.isInteger(length) ||
            start < 0 || length <= 0 || start + length > text.length ||
            splitsPair(start) || splitsPair(start + length)) return;
        publish(id, start, length);
      };
      u.onend = u.onerror = () => {
        if (active !== u) return;
        active = null;
        publish("");
      };
      cancelSpeech();
      active = u;
      publish(id);
      try {
        voice.speak(u);
      } catch (error) {
        u.onerror();
        throw error;
      }
      return {id};
    },
    cancelSpeech,
    speechSynthesisState() {
      let seen, wake;
      const reader = {
        [Symbol.asyncIterator]() { return this; },
        async next() {
          if (readers.has(reader) && state === seen)
            await new Promise(resolve => { wake = resolve; });
          seen = state;
          return {value: state, done: !readers.has(reader)};
        },
        notify() { wake?.(); wake = null; },
        return() {
          readers.delete(reader);
          reader.notify();
          return {done: true};
        },
      };
      readers.add(reader);
      return reader;
    },
    destroy() {
      for (const reader of readers) reader.return();
      cancelSpeech();
    },
  };
}
