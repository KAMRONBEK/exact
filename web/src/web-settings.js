// Rows hold the slot index, key and decoder. Named settings also carry imports and an optional window flag.
// A value that holds a record is kept beside the shape in the row's last element.
// Compare lists by content without serializing unchanged scalar drafts.
function persistSnapshot(value) {
  return Array.isArray(value) ? JSON.stringify(value) : value;
}
/*record{*/function persistText(row, value) {
  return JSON.stringify(row[5] ? [row[5], value] : value);
}
/*}else{*//*}record*//*settings{*/const SETTING_BYTES = 16384;
function fitsSetting(text) {
  return text.length <= SETTING_BYTES && new TextEncoder().encode(text).length <= SETTING_BYTES;
}/*}else{*//*}settings*/
function persistDecode(row, raw/*legacy{*/, path/*}else{*//*}legacy*/) {
  if (raw === null) return undefined;
  /*settings{*/if (/*legacy{*/!path && /*}else{*//*}legacy*/row[3] && !fitsSetting(raw)) return undefined;/*}else{*//*}settings*/
  try {
    let item = JSON.parse(raw);
    /*legacy{*/if (path) for (const field of path) {
      if (item === null || typeof item !== 'object' || !Object.hasOwn(item, field)) return undefined;
      item = item[field];
    }/*}else{*//*}legacy*/
    const result = row[2](item);
    /*legacy{*/if (path && result !== undefined && !fitsSetting(/*record{*/persistText(row, result)/*}else{*/JSON.stringify(result)/*}record*/)) return undefined;/*}else{*//*}legacy*/
    return result;
  } catch { return undefined; }
}
/*account{*/let persistPartition;
function persistOpen(name) {
  persistPartition = name;
  /*tab{*/// `null` is a fence. A confirmed session keeps only its own values in this tab.
  if (name !== null) try {
    for (const key of Object.keys(globalThis.sessionStorage))
      // An account's name holds no colon.
      if (key.slice(key.indexOf(':') + 1).startsWith(PERSIST_PRE) && !key.startsWith(name + ':')) globalThis.sessionStorage.removeItem(key);
  } catch {}
  /*}else{*//*}tab*/if (!name) return;
  for (const row of PERSIST_SLOTS) {
    row[1] = name + ':' + row.base;
    write(row[0], persistHydrate(row[0], row.initial));
  }
}
/*}else{*//*}account*/function persistHydrate(index, initial) {
  const row = PERSIST_SLOTS.find(r => r[0] === index);
  if (!row) return initial;
  /*account{*/if (!persistPartition) {
    row.initial = initial;
    row.base = row[1];
    return initial;
  }
  /*}else{*//*}account*//*initial{*/row.initial = initial;/*}else{*//*}initial*/
  const key = row[1];
  let value, why;
  try {
    const storage = /*window{*/row[4] ? globalThis.sessionStorage : /*}else{*//*}window*/globalThis.localStorage;
    const current = storage.getItem(key);
    value = persistDecode(row, current);
    if (current !== null && value === undefined) why = "What was saved is too long or does not fit the state's type.";
    /*settings{*/if (current === null && row[3]) {
      value = persistDecode(row, storage.getItem(key + ':import'));
      /*legacy{*/if (value === undefined/*forget{*/ && storage.getItem(key + ':import') !== ''/*}else{*//*}forget*/) {
        for (const [source, path] of row[3]) {
          value = persistDecode(row, storage.getItem(source), path);
          if (value === undefined) continue;
          // A choice made concurrently by another page always owns the primary key.
          try { storage.setItem(key + ':import', /*record{*/persistText(row, value)/*}else{*/JSON.stringify(value)/*}record*/); } catch {}
          break;
        }
      }/*}else{*//*}legacy*/
    }/*}else{*//*}settings*/
  } catch (error) { why = error; }
  if (why) console.warn(key + ' was not read, so the state starts from its declared value. ' + why);
  if (value === undefined) value = initial;
  row.saved = persistSnapshot(value);
  return value;
}
/*origin{*//*shares{*/// What another tab has saved since. `named` is the key of an event, whose value can be gone.
function persistNews(named, empty) {
  const news = [];
  /*account{*/if (!persistPartition) return news;
  /*}else{*//*}account*/try {
    for (const row of PERSIST_SLOTS) {
      /*window{*/if (row[4]) continue;/*}else{*//*}window*/
      const raw = empty ? null : globalThis.localStorage.getItem(row[1]);
      /*settings{*/// An imported value is saved under its own key until it changes.
      if (!empty && raw === null && named !== row[1] && globalThis.localStorage.getItem(row[1] + ':import')) continue;
      /*}else{*//*}settings*/const value = raw === null ? row.initial : persistDecode(row, raw);
      if (value === undefined) continue;
      const next = persistSnapshot(value);
      if (next !== row.saved) news.push([row, value, next, empty ? undefined : raw]);
    }
  } catch { return null; }
  return news;
}
// `heard` keeps `persistSave` from storing the value again. After a refused turn it can be old, so
// `persistSave` compares it with the storage.
function persistHear(named, cleared) {
  /*views{*/// A guarded page clears the old view while the new one loads.
  turn.bare = true;
  /*}else{*//*}views*/const slots = read();
  for (const [row, value, next, raw] of persistNews(named, cleared) ?? persistNews(named, true)) {
    row.heard = [next, raw];
    slots[row[0]] = value;
  }
  // The guard reads the slots in this turn, before its queued writes run.
  restore(slots);
}
let persistRetry;
function persistChange(event, expired) {
  const {storageArea, key} = event;
  if (hidden || !r.isConnected) return;
  const saves = 'exact:saves:' + routeAfKey;
  if (key === saves) {
    if (!persistRetry || event.newValue !== null) return;
  } else if (key !== null && !PERSIST_SLOTS.some(row => /*window{*/!row[4] && /*}else{*//*}window*/row[1] === key)) return;
  try {
    if (storageArea !== globalThis.localStorage) return;
    // The reset follows the values. If the sending tab closes mid-save, try once without its mark.
    const mark = storageArea.getItem(saves);
    clearTimeout(persistRetry);
    persistRetry = 0;
    if (mark && mark !== expired && Date.now() - mark < 1000) {
      persistRetry = setTimeout(() => persistChange(event, mark), 1000);
      return;
    }
  } catch { return; }
  // Storage can be ahead of the reset event.
  if (typeof $hearReset === 'function') {
    if (typeof routeFenceSync === 'function') {
      const rec = routeAfRead();
      if (rec && routeAfNum(rec.g) > routeAfNum(routeAuthGen)) return routeFenceSync(rec.g, rec.u, false, rec.w);
    }
    $hearReset();
  }
  if (persistNews(key)?.length) turn(() => persistHear(key));
}
/*}else{*/function persistChange({storageArea, key, newValue}) {
  if (/*account{*/!persistPartition || /*}else{*//*}account*/hidden || !r.isConnected) return;
  const updates = [];
  try {
    if (storageArea !== globalThis.localStorage) return;
    for (const row of PERSIST_SLOTS) {
      /*window{*/if (row[4]) continue;/*}else{*//*}window*/
      if (key !== null && key !== row[1]) continue;
      // A newer write can overtake a queued change, even a clear.
      if (storageArea.getItem(row[1]) !== newValue) continue;
      const value = newValue === null ? row.initial : persistDecode(row, newValue);
      if (value === undefined) continue;
      const next = persistSnapshot(value);
      if (next !== row.saved) updates.push([row, value, next, row.saved]);
    }
  } catch { return; }
  if (!updates.length) return;
  // persistSave runs inside the turn. Stage its comparison value and undo it on refusal.
  const result = turn(() => {
    for (const [row, value, next] of updates) {
      row.saved = next;
      write(row[0], value);
    }
  });
  if (result !== 'Accepted') {
    for (const [row, , , previous] of updates) row.saved = previous;
  }
}
/*}shares*/addEventListener('storage', persistChange);
/*}else{*//*}origin*/
/*hears{*/// The restored states belong to the person before the `reset` of another tab. The history entry
// takes the number of that reset, so that `past-page.js` keeps what is chosen from here on.
// Clearing the storage is a reset too. It takes the number away, so the count starts again at 0.
function persistHearReset(cleared) {
  // A page that cannot read the storage would take it for cleared.
  try { globalThis.localStorage.length; } catch { return; }
  const gen = routeAfRead()?.g ?? '0', next = routeAfNum(gen), now = routeAfNum(routeAuthGen);
  if (!published || !cleared && (next ? next <= now : !now)) return;
  routeEndRestored();
  routeAuthGen = gen;
  routeAfTab();
  turn(() => {});
  writeRecord({});
}
addEventListener('storage', ({key, storageArea}) => {
  if (key === routeAfKey) persistHearReset();
  else if (key === null && storageArea !== globalThis.sessionStorage) persistHearReset(true);
});
document.addEventListener('visibilitychange', () => { if (!document.hidden) persistHearReset(); });
addEventListener('pageshow', ({persisted}) => { if (persisted) persistHearReset(); });
/*}else{*//*}hears*/
/*forgets{*/// The initial value that the turn stores. Its key goes once the turn stands.
function persistForget(index, value) {
  browserCommands.push([persistRemove, index, persistSnapshot(value)]);
  return value;
}
function persistRemove(index, initial) {
  /*account{*/if (!persistPartition) return;
  /*}else{*//*}account*/const row = PERSIST_SLOTS.find(r => r[0] === index);
  // A later assignment chooses this value. Other removals may still be pending.
  if (persistSnapshot(read()[index]) !== initial) return persistSave([row]);
  const key = row[1];
  try {
    const storage = /*window{*/row[4] ? globalThis.sessionStorage : /*}else{*//*}window*/globalThis.localStorage;
    storage.removeItem(key);
    // The empty import keeps the next start from importing the older key again.
    /*settings{*/if (row[3]) /*legacy{*/if (row[3].length) storage.setItem(key + ':import', ''); else /*}else{*//*}legacy*/storage.removeItem(key + ':import');/*}else{*//*}settings*/
    // After a refused removal, the next accepted turn saves the initial value.
    row.saved = initial;
    row.lost = 0;
  } catch (why) {
    console.warn(key + ' was not forgotten. The next start reads the last saved value. ' + why);
  }
}
/*}else{*//*}forgets*//*fences{*/// Another tab takes the values with the `reset`, so they are stored before it hears of that.
function persistFence(commit) {
  const saves = 'exact:saves:' + routeAfKey;
  try { globalThis.localStorage.setItem(saves, Date.now()); } catch {}
  persistSave();
  /*forget{*/// Consume the forgets here so the command queue cannot repeat them after the reset.
  for (let i = 0; i < browserCommands?.length;) {
    const [run, ...args] = browserCommands[i];
    if (run === persistRemove) {
      browserCommands.splice(i, 1);
      run(...args);
    } else i++;
  }
  /*}else{*//*}forget*/commit();
  try { globalThis.localStorage.removeItem(saves); } catch {}
}
// A broadcast can arrive before any of the writes. Wait for the last one, even across tasks.
function persistTold(sent, receive, delay = 1) {
  if (routeAfNum(routeAuthGen) >= routeAfNum(sent.g)) return;
  if (!sent.s || routeAfNum(routeAfRead()?.g) >= routeAfNum(sent.g)) return receive();
  if (delay < 1000) setTimeout(() => persistTold(sent, receive, delay * 2), delay);
  else routeFenceSync(null, '/', true);
}
/*}else{*//*}fences*/function persistSave(/*forget{*/rows/*}else{*//*}forget*/) {/*account{*/
  if (!persistPartition) return;/*}else{*//*}account*/
  const values = read();
  for (const row of /*forget{*/rows ?? /*}else{*//*}forget*/PERSIST_SLOTS) {
    const [index, key] = row;
    /*forget{*/if (browserCommands?.some(([run, slot]) => run === persistRemove && slot === index)) continue;
    /*}else{*//*}forget*/try {
      const value = values[index];
      const next = persistSnapshot(value);
      if (next === undefined || row.saved === next) continue;
      /*shares{*/const heard = row.heard;
      row.heard = undefined;
      // If the reset reached us without its values, keep the defaults here only.
      if (heard?.[0] === next && (heard[1] === undefined || heard[1] === globalThis.localStorage.getItem(key))) {
        row.saved = next;
        continue;
      }
      /*}else{*//*}shares*//*settings{*/const stable = row[3];/*}else{*//*}settings*/
      const limit = /*settings{*/stable ? SETTING_BYTES : /*}else{*//*}settings*/65536;
      const tooLong = 'Keep its JSON within ' + limit / 1024 + ' KiB.';
      // Even without escapes, JSON adds two quotes. UTF-8 needs at least one byte per code unit.
      if (typeof value === 'string' && value.length + 2 > limit) throw tooLong;
      const json = Array.isArray(value)/*record{*/ && !row[5]/*}else{*//*}record*/ ? next : /*record{*/persistText(row, value)/*}else{*/JSON.stringify(value)/*}record*/;
      if (/*settings{*/stable ? !fitsSetting(json) : /*}else{*//*}settings*/json.length > limit) throw tooLong;
      /*window{*/(row[4] ? globalThis.sessionStorage : globalThis.localStorage)/*}else{*/globalThis.localStorage/*}window*/.setItem(key, json);
      // A refused write must still be eligible on the next accepted turn.
      row.saved = next;
      row.lost = 0;
    } catch (why) {
      if (!row.lost) console.warn(key + ' was not saved. The next start reads the last saved value. ' + why);
      row.lost = 1;
    }
  }
}
