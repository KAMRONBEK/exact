// `entry` is the app's record of the send or read that makes the call, or says how to ask whether
// the read still waits.
function $testCall(name, args, run, entry) {
  const hook = globalThis.__exactSourceCall, send = entry?.mutation;
  return hook ? hook(name, structuredClone(args), run, {
    target: send === undefined ? '' : hostTargets[1][mutations[send].base ?? send],
    ticket: entry?.capability?.ticket,
    read: entry?.read,
    resource: entry?.resource,
    live: entry?.live ?? (() => entry?.status !== 'Cancelled'),
    imported: !!entry?.imported,
  }) : run();
}
const $testOperations = {/*operations*/};
function $testOperation(module, operation, args, run, entry) {
  const name = $testOperations[module + ' ' + operation];
  return name ? $testCall(name, args, run, entry) : run();
}
{
  const values = {/*values*/};
  const has = name => Object.hasOwn(values, name);
  const persisted = typeof PERSIST_SLOTS === 'undefined' ? [] : PERSIST_SLOTS;
  // The sends of each source that a mutation names, and the failures and refused turns that no
  // check has read. Only a committed turn sends.
  const sent = {/*sent*/}, fetches = [/*fetches*/], failed = new Map();
  const refusals = [];
  let failures = [], sending = [], serial = 0, landing = 0;
  const text = value => JSON.stringify(value, (_, v) =>
    v === undefined ? null : typeof v === 'number' && !Number.isFinite(v) ? String(v) : v) ?? 'null';
  const read = name => has(name) ? structuredClone(values[name]()) : undefined;
  function fail(send, rows, names, active = []) {
    rows.forEach((row, i) => {
      for (const kind of ['failure', 'failureMore']) {
        const key = [send, i, kind].join(), why = row[kind] ?? null;
        if (why && failed.get(key) !== why)
          failures.push({ticket: landing, read: row.seq ?? active[i], target: names[i] ?? names[row.base ?? row.family], send, message: why[1] || 'failed'});
        failed.set(key, why);
      }
    });
  }
  const run = turn;
  turn = (...body) => {
    // The handler of a focus that this turn moves runs its own turn inside this one.
    const outer = sending, own = sending = [];
    // A page of a read forgets its request when it fails.
    const active = typeof resources === 'undefined' ? [] : resources.map(row => row.active);
    const result = run(...body);
    sending = outer;
    if (result === 'CommitRefused') refusals.push(String(turn.error?.message ?? turn.error));
    else for (const [source, args, order] of own) {
      // A module operation comes as its module and its name.
      const name = Array.isArray(source) ? $testOperations[source[0] + ' ' + source[1]] : fetches[source] ?? source;
      const row = sent[name];
      if (!row) continue;
      row[0]++;
      if (!(order < row[2])) row.splice(1, 2, args.map(text), order);
    }
    if (typeof resources !== 'undefined') fail(false, resources, hostTargets[0], active);
    if (typeof mutations !== 'undefined') fail(true, mutations, hostTargets[1]);
    return result;
  };
  if (typeof prepareSend === 'function') {
    const start = prepareSend;
    prepareSend = (index, source, args, ...key) => {
      start(index, source, args, ...key);
      sending.push([source, args, ++serial]);
    };
  } else if (typeof send === 'function') {
    const start = send;
    send = (index, source, args, ...key) => {
      start(index, source, args, ...key);
      sending.push([source, args, ++serial]);
    };
  }
  // A page without requests has no `deliver`, and its `complete` is a constant.
  if (typeof deliver === 'function') {
    const take = complete;
    complete = (capability, reply) => {
      landing = capability.ticket;
      try { return take(capability, reply); } finally { landing = 0; }
    };
  }
  globalThis.__exactTest = {
    has,
    // Stage the language and the browser facts for the opening turn, whose guards and
    // actions read them.
    async prepare(keys) {
      for (const key of keys) {
        if (!persisted.some(row => row[1] === key && 'saved' in row))
          throw Error('The page did not restore the stored setting ' + key);
      }
      this.staging = true;
      try {
        if (typeof $textsSelect === 'function') await $textsSelect();
        if (typeof platformFirst === 'function') platformFirst();
      } finally { this.staging = false; }
    },
    read,
    // The JSON of each named value, and the count and last arguments of the sends to a source.
    committed: (names, source) => [names.map(name => has(name) ? text(read(name)) : null), sent[source]?.slice(0, 2) ?? null],
    refusals,
    failures: () => [failures.splice(0), refusals.splice(0).map(why => 'a turn was refused: ' + why)],
    persistKeys: Object.fromEntries(persisted.map(([i, key]) => [hostSlots[i], key])),
    // The rows after the declared resources are individual members of keyed resources.
    pending: () => hostTargets[0].filter((_, i) => resources[i].pending || resources[i].pendingMore).length,
  };
}
