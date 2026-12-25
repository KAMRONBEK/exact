function $testCall(name, args, run) {
  const hook = globalThis.__exactSourceCall;
  return hook ? hook(name, structuredClone(args), run) : run();
}
{
  const values = {/*values*/};
  const has = name => Object.hasOwn(values, name);
  const persisted = typeof PERSIST_SLOTS === 'undefined' ? [] : PERSIST_SLOTS;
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
    read: name => has(name) ? structuredClone(values[name]()) : undefined,
    persistKeys: Object.fromEntries(persisted.map(([i, key]) => [hostSlots[i], key])),
    // The rows after the declared resources are individual members of keyed resources.
    pending: () => hostTargets[0].filter((_, i) => resources[i].pending || resources[i].pendingMore).length,
  };
}
