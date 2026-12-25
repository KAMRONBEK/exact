// Upgrade the initial textarea before adoption reads the draft. An input
// method already editing the native control keeps it for that mount.
for(const field of r.querySelectorAll('/*fields*/')){
  if(field.composing)continue;
  const n=styledEditor();
  if(!n._styled)continue;
  for(const a of field.attributes)n.setAttribute(a.name,a.value);
  n.defaultValue=field.defaultValue;
  n.value=field.value;
  const active=field===document.activeElement;
  n.setSelectionRange(field.selectionStart,field.selectionEnd,field.selectionDirection);
  if(r._log)field._editorNode=n;
  if(r._draftEdits)(r._draftEdits.upgrades??=[]).push([field,n]);
  field.replaceWith(n);
  if(active)n.focus({preventScroll:true});
}
// Replay each edit at its original position among presses.
for(const entry of r._log??[])if(entry[0]?._editorNode)entry[0]=entry[0]._editorNode;
