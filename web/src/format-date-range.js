function $dateRange(start,end,style){
  if(!$date(start,0,'iso')||!$date(end,0,'iso'))return '';
  const same=n=>start.slice(0,n)===end.slice(0,n),month=style==='month-year';
  const last=$date(end,0,month||same(4)?style:'medium');
  if(same(month?7:10))return last;
  if(!same(4))return $date(start,0,month?style:'medium')+' – '+last;
  if(month)return $date(start,0,style).split(' ')[0]+' – '+last;
  return $date(start,0,'month-day')+' – '+(same(7)?last.slice(4):last);
}
