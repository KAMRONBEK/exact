(()=>{
  // An entry of `loads` is a promise until its table arrives, and `true` from then on.
  const ids=/*ids*/,tables=/*tables*/,loads=/*loads*/,of=$textsChoice=>{/*lookup*/return resolved;};
  const get=(l,id)=>{
    const at=l+'/'+id,path='exact-texts/'+at+'.json';
    return loads[at]??=fetch('/'+path).then(res=>{
      if(!res.ok)throw Object.assign(Error(res.status),{gone:res.status===404||res.status===410});
      return res.json();
    }).then(table=>{
      Object.assign(tables[l]??=Object.create(null),table);
      loads[at]=true;
    }).catch(error=>{
      delete loads[at];
      // A server with a fallback page answers a missing file with HTML.
      throw Object.assign(error,{path,gone:error.gone||error.name==='SyntaxError'});
    });
  };
  // The files that the views of this page have in some language and not yet in `l`.
  const late=l=>[...new Set(Object.keys(loads).map(at=>at.split('/')[1]))].filter(id=>loads[l+'/'+id]!==true);
  const texts={
    ids,tables,of,late,run:0,l:/*first*/,
    now:()=>[texts.l],
    load:name=>ids[name]&&Promise.all(texts.now().map(l=>get(l,ids[name]))),
    // A view that starts to load during the wait needs its texts in `l` too.
    async fill(l){for(let rest;(rest=late(l)).length;)await Promise.all(rest.map(id=>get(l,id)));},
    /*open{*/
    open:names=>Promise.all(['',...names].map(name=>texts.load(name))).catch(error=>{
      /*fallback{*/
      if(texts.l===/*base*/)throw error;
      console.error('Exact texts did not load',texts.failed=texts.l,error);
      texts.l=/*base*/;
      return texts.open(names);
      /*}else{*/throw error;/*}fallback*/
    })
    /*}else{*//*}open*/
  };
  return texts;
})()
