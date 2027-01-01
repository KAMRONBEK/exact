// One output per document. Mounts share decoded files but own their voices.
const soundCommand = (() => {
  const files = new Map(SOUND_FILES);
  const clock = () => globalThis.exactClock?.now() ?? performance.now();
  const origin = () => r._exactClockOrigin ??= clock();
  if (document.prerendering) document.addEventListener('prerenderingchange', origin, {once:true});
  else origin();
  const output = document._exactSounds ??= {buffers:new Map()};
  const voices = r._exactVoices ??= new Set();
  const drop = why => console.warn('Sound dropped', why);
  function load(url/*loop{*/,rate/*}else{*//*}loop*/) {
    if (output.buffers.has(url)) return output.buffers.get(url);
    const decoded = fetch(url).then(response => {
      if (!response.ok) throw Error(url+' answered '+response.status);
      return response.arrayBuffer();
    })
      .then(bytes => /*loop{*/
        // Resampled to the output's rate, the ends of a clip would not join.
        new OfflineAudioContext(1,1,rate)/*}else{*/output.ctx/*}loop*/.decodeAudioData(bytes))
      .then(data => { output.buffers.set(url,data); return data; })
      .catch(why => { output.buffers.delete(url); drop(why); });
    output.buffers.set(url,decoded);
    return decoded;
  }
  function prepare(event) {
    cancelWarmup();
    if (events.signal.aborted || !r.isConnected || !globalThis.AudioContext) return;
    const ctx = output.ctx ??= new AudioContext();
    if (event?.isTrusted) {
      output.activated = true;
      // A touch grants activation at pointerup, so a resume at its pointerdown could stay pending.
      if (ctx.state !== 'running' && (navigator.userActivation?.isActive ?? event.type !== 'pointerdown'))
        output.unlock ??= ctx.resume().catch(drop).then(() => { output.unlock = null; });
    }
    for (const [url/*loop{*/,,rate/*}else{*//*}loop*/] of files.values()) load(url/*loop{*/,rate/*}else{*//*}loop*/);
  }
  const events = new AbortController();
  for (const name of ['pointerdown','pointerup','keydown','click'])
    document.addEventListener(name, prepare, {capture:true, signal:events.signal});
  let idle, frame = requestAnimationFrame(() => {
    frame = null;
    idle = globalThis.requestIdleCallback?.(prepare, {timeout: 2000}) ?? setTimeout(prepare);
  });
  function cancelWarmup() {
    if (frame != null) cancelAnimationFrame(frame);
    if (idle != null) (globalThis.requestIdleCallback ? globalThis.cancelIdleCallback : clearTimeout)(idle);
    frame = idle = null;
  }
  function stop(v, time) {
    v.end = Math.min(v.end,time);
    v.source?.stop(v.end);
  }
  function retire() {
    cancelWarmup();
    for (const v of voices) stop(v, 0);
    voices.clear();
    events.abort();
    observer.disconnect();
  }
  const observer = new MutationObserver(() => { if (!r.isConnected) retire(); });
  observer.observe(document, {subtree:true, childList:true});
  r.addEventListener('exact-retire', retire, {signal:events.signal});
  addEventListener('pagehide', e => { if (!e.persisted) retire();/*loop{*/ else leave([]);/*}else{*//*}loop*/ }, {signal:events.signal});

  const glide = (from, to, at, ramp=0) => ({from,to,at,ramp});
  const reach = (g, t) => t < g.at+g.ramp ? g.from+(g.to-g.from)*(t-g.at)/g.ramp : g.to;
  function follow(param, g, now) {
    param.cancelScheduledValues(now);
    param.setValueAtTime(g.ramp ? g.from : g.to, now);
    if (g.ramp) param.linearRampToValueAtTime(g.to, now+g.ramp);
  }
  // `left` is the file time that remains when the rate's glide begins.
  function remaining(v, t) {
    const {from,to,at,ramp} = v.glides[1], elapsed = t-at, linear = Math.min(elapsed,ramp);
    return v.left - elapsed*to - linear*(from-to)*(1-linear/(ramp||1)/2);
  }
  function active(v, t) {
    return v.start <= t && t < v.cut && remaining(v,t) > 0;
  }
  // Forget ended voices and sort the rest. `end` is when a voice stops. `cut` also counts
  // the next voice of its group, whose file may still be loading.
  function order(now) {
    for (const v of voices) {
      // Replaced at its own start, it never sounds.
      if (v.end<=v.start) voices.delete(v);
      if (v.start>now) continue;
      // A voice that waits for its file has played nothing, but its glides run.
      if (!v.source) v.glides = v.glides.map(g => glide(reach(g,now),g.to,now,Math.max(0,g.at+g.ramp-now)));
      if (v.end<=now || remaining(v,now)<=0) voices.delete(v);
    }
    const sorted = [...voices].sort((a,b) => a.start-b.start || a.id-b.id), next = {};
    for (let i=sorted.length; i--;) {
      const v = sorted[i];
      v.cut = Math.min(v.end, v.group ? next['$'+v.group] ?? Infinity : Infinity);
      next['$'+v.group] = v.start;
    }
    return sorted;
  }
  function checkWaiting(now) {
    if (voices.size <= 32) return;
    const scheduled = order(now);
    for (const [i,v] of scheduled.entries()) {
      if (v.start<=now || v.cut<=v.start) continue;
      let count = 0;
      for (let j=0; j<i; j++) {
        if (active(scheduled[j],v.start) && ++count===32) {
          // The voices that fill the slots leave none for the one that `v` was to replace.
          for (const w of voices) if (w.group && w.group===v.group && w.cut===v.start) stop(w,v.start);
          stop(v,now);
          voices.delete(v);
          v.cut = v.start; // It no longer fills a slot at a later start.
          drop('32 voices sounding');
          break;
        }
      }
    }
  }
  function full(v) {
    for (const t of [v.start, ...Array.from(voices, w => w.start)]) {
      if (!active(v,t)) continue;
      let count = 0;
      for (const w of voices)
        if ((!v.group || w.group !== v.group) && active(w,t) && ++count >= 32) return true;
    }
    return false;
  }
  function play([src,at,gain,group,rate,pan/*loop{*/,loop/*}else{*//*}loop*/], ctx, now, asked/*loop{*/,page/*}else{*//*}loop*/) {
    if (events.signal.aborted) return;
    const [url, length/*loop{*/, fileRate/*}else{*//*}loop*/] = files.get(src) ?? [];
    if (!url) return drop('Declare '+src+' with sound');
    if (!output.activated || ctx?.state !== 'running') return drop('Audio is blocked');
    if (at != null && !Number.isFinite(at)) return drop('Invalid at');
    const target = at == null ? asked : Math.max(asked,at+origin());
    // Opening the device or decoding can outlast the hit's own time.
    const late = () => /*loop{*/!loop && /*}else{*//*}loop*/clock()-target > 100 && (drop('Audio was not ready in time'), true);
    if (late()) return;
    let start = now;
    if (at != null) {
      const stamp = ctx.getOutputTimestamp?.();
      // Readings of the output clock vary, so hits due at one time share the first one's start.
      const tied = [...voices].find(w => w.due===target);
      start = Math.max(now, tied ? tied.start : stamp?.performanceTime
        ? stamp.contextTime+(target-stamp.performanceTime)/1000
        : now+(target-clock())/1000);
    }
    const sorted = order(now), v = {id:voices.last=(voices.last??0)+1,due:target,start,group:group??'',
      cut:Infinity,end:Infinity,left:/*loop{*/loop?Infinity:length,page:loop?page:null/*}else{*/length/*}loop*/,glides:[gain,rate,pan??0].map(x => glide(x??1,x??1,start))};
    if (start>now && sorted.filter(w => w.start>now && active(w,w.start)).length>=256) return drop('256 voices waiting');
    if (group) for (const w of sorted) if (w.group===group && w.start>start) {
      v.cut = Math.min(v.cut,w.start);
      if (w.source) v.end = Math.min(v.end,w.start);
    }
    if (full(v)) return drop('32 voices sounding');
    voices.add(v);
    function begin(data) {
      if (!voices.has(v)) return;
      if (!data || ctx.state!=='running' || late()) return voices.delete(v);
      const now = ctx.currentTime;
      order(now);
      if (!voices.has(v)) return;
      const begins = Math.max(start,now);
      // Only a voice that sounds ends the earlier ones of its group.
      if (group) for (const w of voices)
        if (w.group===group && (w.start<start || w.start===start && w.id<v.id)) stop(w,begins);
      const source = v.source = ctx.createBufferSource();
      source.buffer = data;
/*loop{*/      source.loop = loop===true;
/*}else{*//*}loop*/      const level = ctx.createGain(), stereo = ctx.createStereoPanner();
      source.connect(level).connect(stereo).connect(ctx.destination);
      source.onended = () => voices.delete(v);
      v.params = [level.gain, source.playbackRate, stereo.pan];
      v.params.forEach((param,i) => follow(param,v.glides[i],now));
      source.start(begins);
      if (v.end<Infinity) source.stop(v.end);
      if (begins>start) checkWaiting(now);
    }
    const buffer = load(url/*loop{*/,fileRate/*}else{*//*}loop*/);
    if (buffer.then) buffer.then(begin);
    else begin(buffer);
  }
  const clamp = (x,lo,hi) => x == null ? null : Math.max(lo,Math.min(hi,x));
  /*loop{*/
  // The visits that a person has not left: the one in front, and beneath each modal, with
  // whatever it pushed, the visit that it opened over.
  function shown() {
    /*loop-routes{*/
    const visits = [];
    let open = true;
    for (let i = nav.stack.length; i--;) {
      const [id,name] = nav.stack[i];
      if (open) visits.push(id);
      /*loop-asked{*/// What the mounted page asks for replaces what its route declares.
      const asked = r.querySelector('[data-exact-visit="'+id+'"][navigationpresentation]')?.getAttribute('navigationpresentation');
      /*}else{*//*}loop-asked*/open = /*loop-asked{*/['modal','sheet','fullscreen'].includes(asked) || asked!=='push' && /*}else{*//*}loop-asked*//*loop-modal{*/!!routeRows.find(row => row.name===name)?.presentation/*}else{*/false/*}loop-modal*/;
    }
    return visits;
    /*}else{*/return [0];/*}loop-routes*/
  }
  function leave(visits = shown()) {
    for (const v of voices) if (v.page!=null && !visits.includes(v.page)) {
      stop(v,0);
      voices.delete(v);
    }
  }
  /*}else{*//*}loop*/function command([name,...args], asked = clock()/*loop{*/, page = shown()[0]/*}else{*//*}loop*/) {
    // Keep commands in order while the audio device opens.
    if (output.unlock) {
      output.unlock.then(() => command([name,...args],asked/*loop{*/,page/*}else{*//*}loop*/));
      return;
    }
    const ctx = output.ctx, now = ctx?.currentTime;
    if (name==='playSounds') {
      for (const hit of args[0]) command(['playSound',...hit],asked/*loop{*/,page/*}else{*//*}loop*/);
      return;
    }
    const playing = name==='playSound';
    const [group,gain,rate,pan,time] = playing ? [args[3],args[2],args[4],args[5]] : args;
    if ([gain,rate,pan,time].some(x=>x!=null&&!Number.isFinite(x))) return drop('Nonfinite parameter');
    const values = [clamp(gain,0,1),clamp(rate,.25,4),clamp(pan,-1,1)];
    if (playing) return /*loop{*/args[6] && !shown().includes(page) || /*}else{*//*}loop*/play([args[0],args[1],values[0],group,values[1],values[2]/*loop{*/,args[6]/*}else{*//*}loop*/],ctx,now,asked/*loop{*/,page/*}else{*//*}loop*/);
    order(now);
    for (const v of voices) {
      if (group!=null && v.group!==group) continue;
      if (name==='stopSounds') { stop(v,now); voices.delete(v); continue; }
      const t = Math.max(v.start,now), ramp = v.start>now ? 0 : Math.max(0,time??20)/1000;
      if (rate!=null) v.left = remaining(v,t);
      values.forEach((value,i) => {
        if (value==null) return;
        const g = v.glides[i] = glide(reach(v.glides[i],t),value,t,ramp);
        if (v.source) follow(v.params[i],g,now);
      });
    }
    if (rate!=null) checkWaiting(now);
  }
/*loop{*/  command.leave = leave;
/*}else{*//*}loop*/  return command;
})();
