// Probes that the covered membership checks write into a published page.

export const scopeCovered = 'function scopeCovered(identity,old,version,members,site,key){';

export function once(source, from, to) {
  if (source.split(from).length !== 2) throw Error('Expected one covered-member probe anchor: ' + from);
  return source.replace(from, to);
}

export function instrument(source, eager, detail, perVisit) {
  const flat = source.includes(scopeCovered);
  if (eager === 'full-version') {
    source = once(source, 'const inputs=version(site,key,true);if(',
      'const inputs=version(site,key);if(');
  } else if (eager === 'no-members') {
    source = once(source, scopeCovered, scopeCovered + 'return old;');
  } else if (eager) {
    const check = 'if(shapeSameInputs(inputs,old.memberInputs.slice(old.memberInputs.length-inputs.length))){cacheMembership(old,inputs);return old;}';
    source = once(source, check, '');
  }
  const visit = flat ? 'JSON.stringify(key(v,site))' : 'JSON.stringify(key(v))';
  source = once(source, visit, '(covered&&coveredVisits++,' + visit + ')');
  if (detail) {
    const emit = "return emit(v,id+':'+ordinal";
    source = once(source, emit, "if(covered&&id==='-1')coveredDetail++;" + emit);
  }
  const read = flat ? 'members(site,key)' : 'members()';
  const collect = 'const next=' + read + ',live=';
  const start = perVisit ? 'const start=coveredVisits;' : '';
  const key = flat ? "key" : "identity.slice(identity.indexOf('|')+1)";
  const record = perVisit ? `memberWalks.push([JSON.parse(${key}).at(-1)[1].split(':',1)[0],coveredVisits-start]);` : '';
  return once(source, collect,
    'const next=(()=>{' + start + 'covered=true;try{return ' + read + '}finally{covered=false;' + record + '}})(),live=');
}

export function countVisibleComparisons(source) {
  const read = 'const inputs=version(site,key);';
  source = once(source, read, read + `if(members&&JSON.parse(key).at(-1)[1].split(':',1)[0]==='0')
    globalThis.readVisible=fresh=>{
      const resource=fresh&&resources[0],original=resource?.value;
      if(resource)resource.value=original.slice();
      try{return compareVisible(()=>shapeSameInputs(version(site,key),inputs))}
      finally{if(resource)resource.value=original}
    };`);
  const compare = 'for(let i=0;i<a.length;i++)if(!cacheEqual(a[i],b[i]))return false;';
  return once(source, compare, `for(let i=0;i<a.length;i++){
    if(comparingVisible){if(a[i]===true)visibleComparisons++;if(a===resources[0]?.value)payloadReads++}
    if(!cacheEqual(a[i],b[i]))return false;
  }`);
}

export function countPayloadReads(source) {
  const covered = 'scopeCovered(identity,old,version,members,site,key):old';
  source = once(source, covered, 'compareMembers(()=>scopeCovered(identity,old,version,members,site,key)):old');
  const read = 'for(let i=0;i<a.length;i++)if(!cacheEqual(a[i],b[i]))return false;';
  return once(source, read,
    'for(let i=0;i<a.length;i++){if(comparingMembers&&a===resources[0].value)payloadReads++;if(!cacheEqual(a[i],b[i]))return false;}');
}

// A page keeps the records that an answer repeats. This one takes them as new objects.
export function renewed(source) {
  return once(source, '$retain(row.value,row.decode(parsed))', 'row.decode(parsed)');
}
