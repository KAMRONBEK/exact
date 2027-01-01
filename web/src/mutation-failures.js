/*handlers{*/function stopLanding() {
  if (wake !== null) clearTimeout(wake);
  wake = null;
  pumping = false;
  console.error('Mutation turn limit reached. Check for a cycle of sends between handlers.');
  return verdict = 'CommitRefused';
}

function recordReply(m, failure/*keys{*/, key/*}else{*//*}keys*//*replies{*/, value/*}else{*//*}replies*/) {
  if (failure ? !m.failed : !m.then) return;
  if (m.completed) m.completed = [...m.completed, /*replies{*/[failure, value/*keys{*/, key/*}else{*//*}keys*/]/*}else{*//*keys{*/[failure, key]/*}else{*/failure/*}keys*//*}replies*/];
  if (!m.completed || !Number.isFinite(m.due)) m.due = sample();
}

function runReply(m) {
  /*replies{*/const [error, value/*keys{*/, key/*}else{*//*}keys*/] = m.completed?.shift() ?? [];/*}else{*//*keys{*/const [error, key] = m.completed?.shift() ?? [];/*}else{*/const error = m.completed?.shift();/*}keys*//*}replies*/
  if (m.completed?.length) m.due = sample();
  /*replies{*/if (!error && m.takes) return /*kept.value-handler*/mode => m.then(value, /*keys{*/key, /*}else{*//*}keys*/mode));/*}else{*//*}replies*/
  if (!error) return /*kept.handler*/m.then);
  return /*kept.failure-handler*/mode => {
    m.failed(error, /*keys{*/key, /*}else{*//*}keys*/mode);
    edits = edits.filter(([i, value]) => {
      if (value !== null || mutations[/*instances{*/i<0?~i:/*}else{*//*}instances*/writes[i]] !== m) return true;
      if (m.failure === error) m.failure = null;
      return false;
    });
  });
}/*}else{*//*}handlers*/

/*preparation{*/
const sends = [];
function send(index,source,args/*keys{*/,key/*}else{*//*}keys*/){/*kept.send*/
  sends.push([index, source, args/*keys{*/, key/*}else{*//*}keys*/]);
}

function startSend(m, head) {
  try {
    head.request = requestFor(head.source, head.args);
  } catch (error) {
    if (error?.cause !== 'refused' && error?.cause !== 'error') throw error;
    const failure = [error.cause, sourceNames[head.source] + ': ' + error.message, ''];
    /*refresh{*/reconcile(head.mutation);/*}else{*//*}refresh*/
    /*owners{*/if (!observed(m, head)) return;/*}else{*//*}owners*/if (conclude(m, head.number)) m.failure = failure;
    /*handlers{*/recordReply(m, failure/*keys{*/, head.key/*}else{*//*}keys*/);/*}else{*//*}handlers*/
    return;
  }
  /*owners{*/if (observed(m, head)) /*}else{*//*}owners*/m.failure = null;
  m.active.push(head);
}
/*}else{*//*}preparation*/
