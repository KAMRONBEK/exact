let $lastZone,$zoneFormat;
function $utcOffsetAt(ms,zone){
  ms=Math.trunc(ms);
  if(!(ms>=-62135596800000&&ms<=253402300799999))return null;
  if(zone!==$lastZone){
    try{
      $zoneFormat=new Intl.DateTimeFormat('en-US',{timeZone:zone,timeZoneName:'longOffset'});
    }catch(error){
      if(error instanceof RangeError)return null;
      throw error;
    }
    $lastZone=zone;
  }
  const name=$zoneFormat.formatToParts(ms).find(p=>p.type==='timeZoneName').value;
  if(name==='GMT')return 0;
  const parts=/^GMT([+-])(\d\d):(\d\d)(?::(\d\d))?$/.exec(name);
  if(!parts)return null;
  const seconds=parts[2]*3600+parts[3]*60+Number(parts[4]||0);
  return (parts[1]==='-'?-seconds:seconds)/60;
}
