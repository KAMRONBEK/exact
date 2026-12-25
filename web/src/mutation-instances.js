// The declaration stays idle. Its live copies own their queues and handlers.
// Retired copies keep only transport work and can be reused once it drains.
function mutationInstance(id, key) {
  const base = mutations[id], local = routeLocal(base.slots[0], key);
  if (local.mutation !== undefined) return local.mutation;
  let index = mutations.findIndex(m => m.base !== undefined && m.key === null && !m.active.length && !m.waiting.length);
  if (index < 0) index = mutations.length;
  const bind = handler => handler && ((...params) => handler(key, routeLocal(base.slots[0],key).args, ...params));
  mutations[index] = {...base, base:id, key, active:[], waiting:[],
    then:bind(base.then), failed:bind(base.failed)};
  return local.mutation = index;
}

function checkOutstanding(mutation) {
  if (mutation.base === undefined) return;
  let count = 0;
  for (const row of mutations) {
    if (row.base === mutation.base) count += row.active.length + row.waiting.length;
  }
  if (mutation.mode === 'newest' && mutationPending(mutation)) count--;
  if (count >= 64) throw Error('too many outstanding writes');
}

function publishMutation(m) {
  if (m.base === undefined || m.key === null) return;
  const [value,pending,failure] = m.slots;
  routeWrite(value,m.key,m.value);
  if (pending >= 0) routeWrite(pending,m.key,m.pending);
  if (failure >= 0) routeWrite(failure,m.key,m.failure);
}

function assignMutation(edit,value) {
  const index = ~edit, m = mutations[index];
  m.value = value;
  m.failure = null;
  if (m.mode === 'newest' && withdraw(m)) {/*refresh{*/ended.add(index);/*}else{*//*}refresh*/}
}
