    loaded=true;
    /*region.event*/.signal.throwIfAborted();
    /*redirect{*/const prepare=kernel.default;
    const requests=new Map(),fetchCode=path=>{
      if(!requests.has(path))requests.set(path,get(path));
      return requests.get(path);
    };let activate;
    for(;;){
      const slots=regionState.slots.slice();
      activate=await prepare({r,regionState,destination:url.pathname+url.search/*region.part*/,regionInitial:initial,regionFallback/*region.hints*/})(/*region.event*/.signal,fetchCode);
      if(slots.every((value,i)=>Object.is(value,regionState.slots[i])))break;
    }
    /*}else{*/const activate=kernel.default({r,regionState,destination:url.pathname+url.search/*region.part*/,regionInitial:initial,signal:/*region.event*/.signal,regionFallback});
    /*}redirect*/
    /*region.detach*/
    const refusal=activate();
    if(refusal){loaded=false;throw refusal;}
    }catch(error){if(loaded||travel)regionFallback(/*region.event*/,error);if(/*escape{*//*region.event*/.navigationType!=='escape'&&/*}else{*//*}escape*/!/*region.event*/.signal.aborted&&regionState.entry){const entry=regionState.entry,st=depart.state??null,dk=depart.key,pushed=/*region.event*/.navigationType==='push';navigation.addEventListener('navigateerror',()=>{if(navigation.currentEntry===depart.pending&&location.pathname+location.search!==entry){regionState.native=true;try{if(pushed&&dk&&navigation.entries().some(/*region.entry*/===dk))navigation.traverseTo(dk).finished?.catch?.(()=>{});else history.replaceState(st,'',entry);}finally{regionState.native=false;}}},{once:true});}throw error;}
