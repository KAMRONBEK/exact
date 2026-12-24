function $calendarAdd(key,n,unit){
  if(!Number.isInteger(n)||!/^\d{4}-\d\d-\d\d$/.test(key))return null;
  const d=new Date(key);
  if(!Number.isFinite(+d)||d.toISOString().slice(0,10)!==key)return null;
  const day=d.getUTCDate();
  if(unit==='days'){
    d.setUTCDate(day+n);
  }else{
    const months=unit==='years'?12*n:n;
    d.setUTCMonth(d.getUTCMonth()+months+1,0);
    d.setUTCDate(Math.min(day,d.getUTCDate()));
  }
  const year=d.getUTCFullYear();
  return year>=0&&year<=9999?d.toISOString().slice(0,10):null;
}
