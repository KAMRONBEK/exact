// The history entry holds the state these controls show. The browser restores its own copy by
// the order of the controls, so the value of a screen that is gone can land in another one.
function restoreVisitFields(e){
  if(e?.persisted||hidden||performance.getEntriesByType('navigation')[0]?.type!=='back_forward')return;
  /*fields{*/for(const n of r.querySelectorAll('/*control.targets*/'))if(n._control&&n.model!==undefined/*control.offer*/)controlRepair(n);/*}else{*//*}fields*/
  /*choices{*/for(const o of r.querySelectorAll('select[multiple] option'))if(o.selected!==o.defaultSelected)o.selected=o.defaultSelected;/*}else{*//*}choices*/
  return true;
}
addEventListener('pageshow',restoreVisitFields,true);
