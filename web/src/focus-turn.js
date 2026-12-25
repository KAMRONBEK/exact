let browserCommands;
/*module{*/function turn(body){
  const args=arguments;
/*}else{*/const commitBrowserTurn=turn;
turn=(...args)=>{
/*}module*/  const previous=browserCommands, commands=[];
  /*covered{*/const visit=routeTop()[0];
  commandVisit=null;
  /*}else{*//*}covered*/browserCommands=commands;
  let result;
  try{result=commitBrowserTurn(...args);}
  finally{browserCommands=previous;}
  if(result==='Accepted'){
    /*commit-blur{*/if(previous&&routeBlur.field)previous.push(...commands/*covered{*/.map(([apply,target,key,from=visit])=>[apply,target,key,from])/*}else{*//*}covered*/);else /*}else{*//*}commit-blur*/for(const [apply,target,key/*covered{*/,from=visit/*}else{*//*}covered*/] of commands)/*covered{*/{
      commandVisit=from;
      try/*}else{*//*}covered*//*kept{*/{
      const kept=r._kept, placed=kept?.nodes().map(node=>[node,node.scrollLeft,node.scrollTop])??[];
      apply(target,key);
      for(const [node,left,top] of placed){
        const [x,y]=kept.get(node)??[];
        kept.set(node,[x||node.scrollLeft!==left,y||node.scrollTop!==top]);
      }
    }/*}else{*//*covered{*/{/*}else{*//*}covered*/apply(target,key);/*covered{*/}/*}else{*//*}covered*//*}kept*//*covered{*/
      finally{commandVisit=null;}
    }/*}else{*//*}covered*/
  }
  return result;
};
