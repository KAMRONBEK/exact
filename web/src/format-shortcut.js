function $shortcut(chord,keyboard){
  if(!keyboard||/[\s\p{Cc}]/u.test(chord))return "";
  const parts=chord.split("+"),apple=keyboard==="macos",windows=keyboard==="windows";
  let key;
  if(chord==="+"){parts.length=0;key="Plus"}
  else if(chord.endsWith("++")){parts.splice(-2);key="Plus"}
  else key=parts.pop();
  const mods=["Control","Alt","Shift","Meta"];
  if(parts.includes("Mod")&&(parts.includes("Meta")||parts.includes("Control")))return "";
  const held=parts.map(m=>m==="Mod"?(apple?"Meta":"Control"):m);
  if(!held.every(m=>mods.includes(m)))return "";
  if(Object.hasOwn($keys,key))key=$keys[key][apple?0:windows?1:2];
  else if(/^[a-z]$/.test(key))key=key.toUpperCase();
  else if(key.length!==1&&!/^F(?:[1-9]|[12]\d|3[0-5])$/.test(key))return "";
  const names=apple?["⌃","⌥","⇧","⌘"]:["Ctrl","Alt","Shift",windows?"Windows logo key":keyboard==="linux"?"Super":"Meta"];
  const order=windows?[3,0,1,2]:[0,1,2,3];
  return [...order.filter(i=>held.includes(mods[i])).map(i=>names[i]),key].join(apple?"":"+");
}
