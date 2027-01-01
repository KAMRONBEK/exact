/*math{*/let revealStyle;/*}else{*//*}math*/
function revealPercent(value,size){
  let px;
  /*math{*/
  // Computed CSS keeps mixed lengths as math. Give the browser the percentage
  // basis so it can reduce the expression to pixels without laying out a box.
  if(!value.endsWith('%')){
    revealStyle??=document.createElement('div').style;
    // A rejected assignment leaves the previous declaration in place.
    revealStyle.width='';
    revealStyle.width=value.replace(/(-?[\d.]+(?:e[+-]?\d+)?)%/gi,(_,n)=>n*size/100+'px');
    px=parseFloat(revealStyle.width.replace(/^calc\(/,''));
  }else /*}else{*//*}math*/px=parseFloat(value)*size/100;
  return Number.isFinite(px)?Math.max(0,px):0;
}
