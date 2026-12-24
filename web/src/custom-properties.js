function $customValue(value){
  return typeof value==='number'||typeof value==='string'&&!value.includes('\0')?String(value):null;
}
function $customDepth(value){
  if(value.length<2*(64+1))return true;
  let depth=0;
  // Ignore quoted, commented and escaped brackets.
  for(const [token] of value.matchAll(/\\[\s\S]|"(?:\\[\s\S]|[^"\\])*"|'(?:\\[\s\S]|[^'\\])*'|\/\*[\s\S]*?\*\/|[(){}\[\]]/g)){
    if(token.length===1){
      depth+='([{'.includes(token)?1:-1;
      if(depth>64)return false;
    }
  }
  return true;
}
function $customData(attrs){
  const css={};
  for(const name in attrs)if(name.startsWith('--')){
    const value=attrs[name];
    delete attrs[name];
    // An unfinished quote, escape, comment or block consumes a trailing semicolon.
    css[name]=value&&!value.includes('<')&&CSS.supports(name,value)&&!CSS.supports(name,value+';')&&$customDepth(value)?value:null;
  }
  attrs.$css=css;
  return attrs;
}
