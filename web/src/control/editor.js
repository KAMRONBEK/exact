function controlEditor(n){
  /*control.ime*/
  if(n._editor)return;n._editor=true;
  /*control.keys*/
  /*control.caret*/
  /*control.paste*/
  /*control.editor-input*/
  n.addEventListener('compositionstart',()=>{
    /*control.start-live*/
    n.composing=true;/*control.hold-start*//*control.prior*/
  });
  function finish(e){
    if(!n.composing)return;
    /*control.end-live*/
    /*control.hold-end*//*control.commit*//*control.settled*/
    n.composing=false;
    /*control.debt*//*control.settle*//*control.end-mark*/
  }
  n.addEventListener('compositionend',finish);
  n.addEventListener('focusout',()=>{if(!document.hidden)finish({type:'compositionend',stopPropagation(){}});});
  /*control.blur*/
}
