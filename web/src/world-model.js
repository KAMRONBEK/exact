function modelStart(entry){
  const {capability,request:{model,args/*account{*/,gen/*}else{*//*}account*/}}=entry;/*account{*/
  if(gen!==accountGen)return;/*}else{*//*}account*/
  const answer=reply=>{/*account{*/if(gen===accountGen)/*}else{*//*}account*/complete(capability,reply)};
  moveModel(model,args/*clips{*/,hearsClips/*}else{*//*}clips*/).then(value=>answer({value}),why=>answer({kind:'Refused',message:String(why?.message??why).replace(/^Error: /,'')}));
}
function moveModel(model,[name,place,url]/*clips{*/,listed/*}else{*//*}clips*/){
  return askGame(name,async(handle,state)=>{
    // A later request ends the download of an earlier one, whose file could arrive last.
    const turn=new AbortController(),turns=state.models??=new Map();
    turns.get(place)?.abort('another load or an unload took this place before the model was on the device');
    turns.set(place,turn);
    try{
      if(model==='@unloadModel'){
        await handle.unloadModel(place);
        return /*clips{*/listed?[false,[]]:/*}else{*//*}clips*/false;
      }
      const file=await fetch(url,{signal:turn.signal});
      if(!file.ok)throw `the model's file answered ${file.status}`;
      const upload=await file.arrayBuffer();
      turn.signal.throwIfAborted();
      /*clips{*/const clips=/*}else{*//*}clips*/await handle.loadModel(place,upload);/*clips{*/
      if(listed){
        if(!clips)throw 'the game answers no animations; build it again with game/web/build.mjs';
        // A record is a list of its fields here.
        return [true,clips.map(clip=>[clip.name,clip.duration])];
      }/*}else{*//*}clips*/
      return true;
    }catch(why){
      // WebKit rejects with an AbortError, whatever the reason of the abort.
      throw turn.signal.aborted?turn.signal.reason:why;
    }finally{
      if(turns.get(place)===turn)turns.delete(place);
    }
  });
}
