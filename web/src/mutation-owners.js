// Sends through the last unmount still belong to the session.
function detachMutation(key) {
  const m = mutations[routeLocals.get(key)?.mutation];
  routeLocals.delete(key);
  if (!m) return;
  m.retired = sequence;/*instances{*/if (m.base !== undefined) m.key = null;/*}else{*//*}instances*/
  m.value = m.failure = null;
  m.pending = false;
  m.due = Infinity;
  if (m.completed) m.completed = [];
}

function observed(m, entry) {
  return entry && entry.number > (m.retired ?? 0);
}

// Detached sends come first, so checking the last send is sufficient.
function mutationPending(m) {
  return !!observed(m, m.waiting.at(-1) || m.active.at(-1));
}

function withdraw(m) {
  if (observed(m, m.active.at(-1))) return m.active.pop();
}
