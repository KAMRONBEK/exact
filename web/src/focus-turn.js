let browserCommands;
/*module{*/function turn(body){
  const args=arguments;
/*}else{*/const commitBrowserTurn=turn;
turn=(...args)=>{
/*}module*/  const previous=browserCommands, commands=[];
  browserCommands=commands;
  let result;
  try{result=commitBrowserTurn(...args);}
  finally{browserCommands=previous;}
  if(result==='Accepted'){
    /*commit-blur{*/if(previous&&routeBlur.field)previous.push(...commands);else /*}else{*//*}commit-blur*/for(const [apply,target,key] of commands)/*kept{*/{
      const kept=r._kept, placed=kept?.nodes().map(node=>[node,node.scrollLeft,node.scrollTop])??[];
      apply(target,key);
      for(const [node,left,top] of placed){
        const [x,y]=kept.get(node)??[];
        kept.set(node,[x||node.scrollLeft!==left,y||node.scrollTop!==top]);
      }
    }/*}else{*/apply(target,key);/*}kept*/
  }
  return result;
};
