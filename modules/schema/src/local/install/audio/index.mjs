function mix({durationMs, samples, cues}) {
  if (!Number.isInteger(durationMs) || durationMs < 1 || durationMs > 10000 ||
      !samples.length || samples.length > 16 || !cues.length || cues.length > 128 ||
      samples.reduce((n, sample) => n + sample.length, 0) > 128000)
    throw RangeError("Check the take duration, sample bank and cue count");
  const bank = samples.map(sample => {
    const bytes = atob(sample);
    if (!bytes.length || bytes.length % 2 || btoa(bytes) !== sample)
      throw TypeError("Use base64 mono PCM16 at 48 kHz");
    const pcm = new DataView(Uint8Array.from(bytes, c => c.charCodeAt(0)).buffer);
    return Float32Array.from({length: bytes.length / 2}, (_, i) => pcm.getInt16(i * 2, true) / 32768);
  });
  const frames = new Float32Array(durationMs * 48);
  for (const {sample, atMs, gain} of cues) {
    const sound = bank[sample];
    const start = Math.round(atMs * 48);
    if (!Number.isInteger(sample) || !sound || !(atMs >= 0 && start + sound.length <= frames.length) ||
        !(gain >= 0 && gain <= 1)) throw RangeError("Check the cue index, time and gain");
    const level = Math.fround(gain);
    for (let i = 0; i < sound.length; i++) frames[start + i] += Math.fround(sound[i] * level);
  }
  return frames.map(value => Math.max(-1, Math.min(1, value)));
}

export function implementation(context, host = globalThis) {
  let audio, active, start, issued = 0, take = 0, duration = 0, startClockMs = null;
  const pending = new Set();
  // When the first frame reached the output, on the clock of performance.now().
  function measureStart() {
    const {contextTime, performanceTime} = audio.getOutputTimestamp?.() ?? {};
    if (contextTime >= start && performanceTime > 0 && performanceTime < Infinity)
      startClockMs = performanceTime - (contextTime - start) * 1000;
  }
  function closeIfIdle() {
    if (active || pending.size) return;
    audio?.close();
    audio = null;
  }
  function stopTransport() {
    pending.clear();
    active?.stop();
    active = null;
    closeIfIdle();
    take = duration = 0;
    startClockMs = null;
  }
  return {
    async scheduleSounds(args, {signal} = {}) {
      const frames = mix(args);
      if (signal?.aborted) throw Error("Take cancelled");
      if (audio?.state !== "running" && host.navigator?.userActivation?.isActive === false)
        throw Error("Start playback from a button press");
      const ctx = (audio ??= new host.AudioContext());
      const ticket = ++issued;
      pending.add(ticket);
      function retire() {
        if (pending.delete(ticket)) closeIfIdle();
      }
      signal?.addEventListener("abort", retire, {once: true});
      try {
        await ctx.resume();
        if (ctx !== audio || !pending.has(ticket)) throw Error("Take cancelled");
        const source = ctx.createBufferSource();
        source.buffer = ctx.createBuffer(1, frames.length, 48000);
        source.buffer.getChannelData(0).set(frames);
        source.connect(ctx.destination);
        source.onended = () => {
          if (source !== active) return;
          measureStart();
          active = null;
          closeIfIdle();
        };
        const when = ctx.currentTime + 0.02;
        source.start(when);
        for (const earlier of pending) if (earlier < ticket) pending.delete(earlier);
        active?.stop();
        active = source;
        start = when;
        startClockMs = null;
        take = ticket;
        duration = args.durationMs;
        return take;
      } finally {
        signal?.removeEventListener("abort", retire);
        retire();
      }
    },
    transportTime() {
      if (active) measureStart();
      const ms = active ? Math.max(0, (audio.currentTime - start) * 1000) : duration;
      return {take, timeMs: Math.min(ms, duration), startClockMs};
    },
    stopTransport,
    destroy: stopTransport,
  };
}
