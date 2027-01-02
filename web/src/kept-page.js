let keptMutationSteps = [], keptMutationView = [], keptMutationPainting = false;
function keptMutationOpen(state) { return ['Waiting', 'Sending', 'Checking', 'Closing'].includes(state); }
function keptMutationPending(index) {
  const row = keptMutationRows[index], owner = keptMutationOwner(index);
  const all = keptMutationView.filter(o => o.record.mutation === row.name && o.record.owner === owner);
  return (keptMutationAdapters[index].keeper?.readFailed && all.some(o => !o.record.seen)) || all.some(o => keptMutationOpen(o.state)) ||
    keptMutationSteps.some(s => s.type === 'Send' && s.mutation === row.name && s.owner === owner) ||
    [...keptMutationAdapters[index].tells.values()].some(t => t.record.mutation === row.name && t.record.owner === owner) ||
    (keptMutationAdapters[index].keeper?.inputs ?? []).some(s => s.type === 'Send' && s.mutation === row.name && s.owner === owner);
}
function keptMutationProject() {
  keptMutationPrepare();
  for (const [index, row] of Object.entries(keptMutationRows)) {
    const all = keptMutationView.filter(o => o.record.mutation === row.name && o.record.owner === keptMutationOwner(index));
    const op = all.find(o => keptMutationOpen(o.state)) ?? all.at(-1);
    row.slot(op && (keptMutationOpen(op.state) || op.state === 'Lost') ? [op.record.id, op.record.since, op.record.attempts, op.state.toLowerCase()] : null);
    mutations[index].pending = keptMutationPending(+index);
  }
}
function keptMutationStage(index, source, args) {
  const row = keptMutationRows[index];
  if (!row) return false;
  if (keptMutationOwner(index) === null) throw Error('login changed');
  if (!row.queue && keptMutationPending(index) && !keptMutationSteps.some(s => s.type === 'Forget' && s.mutation === row.name)) return true;
  keptMutationSteps.push({type:'Send', mutation:row.name, owner:keptMutationAdapters[index].owner, index, source, args});
  return true;
}
function keptMutationPrepare() {
  for (const step of keptMutationSteps) {
    if (step.type !== 'Send' || step.record) continue;
    const {index, source, args, owner} = step, row = keptMutationRows[index];
    const now = Date.now(), id = operationId(now);
    step.queue = row.queue;
    /*servers{*/let request;
    try {
      request = keptMutationSources[source](args, id);
    } catch (error) {
      if (error?.cause !== 'error' && error?.cause !== 'refused') throw error;
      step.record = {id, mutation: row.name, owner};
      step.failure = {code: error.cause, message: sourceNames[source] + ': ' + error.message, reason: ''};
      continue;
    }/*}else{*/const request = keptMutationSources[source](args, id);/*}servers*/
    request.mutation = row.name;
    const closing = row.closes === null ? null : keptMutationSources[row.closes]([], id);
    if (closing) closing.mutation = row.name;
    step.record = {
      id, mutation: row.name, owner, place: 0, since: now,
      send_until: now + row.keep, close_until: now + row.within,
      request: JSON.stringify(request), closing: closing && JSON.stringify(closing),
      phase: 'Send', may_have: false, attempts: 0, refusal: null, answer: null, seen: false
    };
    mutations[index].value = null;
    mutations[index].failure = null;
  }
}
function keptMutationEdit(i, v) {
  const index = writes[i], row = keptMutationRows[index];
  if (row && v === null) keptMutationSteps.push({type:'Forget',mutation:row.name,owner:keptMutationAdapters[index].owner,at:Date.now()});
}
function keptMutationWrite(i, v, a) {
  const index = writes[i], row = keptMutationRows[index];
  if (!row) return false;
  a[i] = v;
  mutations[index].failure = null;
  return true;
}
function keptMutationCommit() {
  for (const m of mutations) m.keptTurn?.moved?.();
  const steps = keptMutationSteps;
  keptMutationSteps = [];
  for (const input of steps) keptMutationAdapters[keptMutationIndex[input.record?.mutation ?? input.mutation]].submit(input);
  for (const [index, adapter] of Object.entries(keptMutationAdapters)) adapter.setOwner(keptMutationOwner(index));
}
function keptMutationDecode(record, answer) {
  const {body, pointer} = JSON.parse(answer), raw = JSON.parse(body);
  return mutations[keptMutationIndex[record.mutation]].decode(keptMutationSelect(raw, pointer));
}
const keptMutationSelect = (value, pointer) => pointer ? $pointer(value, pointer) : value;
function keptMutationChanged(index, operations) {
  keptMutationView = [...keptMutationView.filter(o => o.record.mutation !== keptMutationRows[index].name), ...operations.map(op => {
    if (op.state === 'Done') {
      try { keptMutationDecode(op.record, op.record.answer); }
      catch { return {...op, state: 'Lost'}; }
    }
    return op;
  })];
  if (keptMutationPainting) return;
  keptMutationPainting = true;
  queueMicrotask(() => {
    keptMutationPainting = false;
    if (hidden) return;
    turn(() => {
      for (const [index, row] of Object.entries(keptMutationRows)) {
        const all = keptMutationView.filter(o => o.record.mutation === row.name && o.record.owner === keptMutationOwner(index));
        const op = all.find(o => keptMutationOpen(o.state)) ?? all.at(-1);
        const m = mutations[index];
        if (op?.state === 'Done') {
          try { m.value = keptMutationDecode(op.record, op.record.answer); } catch {}
        } else if (!op || keptMutationOpen(op.state)) m.value = null;
      }
    });
  });
}
function keptMutationHandler(m, body, initial = false) {
  const context = m?.keptTurn;
  if (!context) return turn(body);
  const finish = ran => {
    context.stopWaiting?.();
    if (m.keptTurn === context) m.keptTurn = null;
    context.done(ran);
  };
  let before, entered = false;
  const run = mode => {
    if (!context.scope.alive()) throw Error('owner changed');
    context.stopWaiting?.();
    before = context.scope.enter();
    entered = true;
    return body(mode);
  };
  run.kept = (result, error) => {
    if (!entered) return;
    context.scope.leave(before);
    entered = false;
    if (result === 'CommitRefused' && error?.regionPending) {
      const visit = routeTop()[0];
      let waiting = true;
      const dropped = () => { if (waiting) finish(context.scope.alive()); };
      context.moved = () => { if (routeTop()[0] !== visit) dropped(); };
      context.stopWaiting = () => {
        waiting = false;
        context.moved = null;
        removeEventListener('popstate', dropped);
      };
      addEventListener('popstate', dropped);
      error.regionPending.catch(dropped);
      return;
    }
    if (result !== 'Accepted' || !initial || !context.handler) {
      if (result === 'CommitRefused') console.error(error);
      finish(context.scope.alive());
    }
  };
  return turn(run);
}
function keptMutationTell(record, outcome, scope) {
  const index = keptMutationIndex[record.mutation], m = mutations[index];
  if (record.owner !== keptMutationOwner(index) || hidden) return false;
  return new Promise(done => {
    let answer;
    if (outcome.type === 'Failed') {
      const f = outcome.failure;
      answer = {failure: [f.code, f.message, f.reason]};
    } else if (outcome.type === 'Done') {
      try { answer = {value: keptMutationDecode(record, outcome.answer)}; } catch {}
    }
    m.keptTurn = {scope, done, handler: answer && (answer.failure ? m.failed : m.then)};
    if (!answer) {
      // The server may have applied a lost write.
      keptMutationHandler(m, () => {/*refresh{*/reconcile(index);/*}else{*//*}refresh*/});
      return;
    }
    const capability = Object.freeze({session, generation, owner, ticket: ++ticket, kind: 'OneShot'});
    const entry = {mutation: index, number: ++sequence, source: 0, request: {},
      capability, controller: new AbortController(), status: 'Pending'};
    m.active.push(entry);
    book.set(capability, entry);
    /*kept.trace*/
    complete(capability, {keptMutation: answer});
  });
}
const keptMutationAdapters = Object.fromEntries(Object.entries(keptMutationRows).map(([index, row]) => [index, new KeptAdapter({
  app: /*kept.app*/, mutation: row.name, owner: keptMutationOwner(index),
  changed: operations => keptMutationChanged(index, operations), tell: keptMutationTell, currentOwner: () => keptMutationOwner(index),
  select: (value, request) => keptMutationSelect(value, request.pointer),
  validate(record, value) {
    mutations[keptMutationIndex[record.mutation]].decode(value);
  },
  failure(request, response, body) {
    const [code, message, reason] = decodeReply({mutation: keptMutationIndex[request.mutation], source: request.source}, {status: response.status, body}).failure;
    return {code, message, reason};
  },
  fetch(request, controller) {
    const options = {method: request.method, headers: request.headers,
      body: request.body || undefined, signal: controller.signal, redirect: 'error', credentials: /*kept.credentials*/};
    return /*kept.fetch*/;
  }
})]));
